// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The mesh connection supervisor: the connection registry (ONE registration
//! point covering both directions), the snapshot poll/install/sweep loop, the
//! static-peer redial machinery, and the daemon-facing [`MeshSupervisor`]
//! API.
//!
//! Concurrency shape: an actor-style single event loop. The registry is a
//! plain `HashMap` owned by the loop task — no lock; leaf tasks (per-conn
//! pinger/attendant/watcher, one-shot dial attempts, the accept loop) only
//! SEND [`Event`]s. The one lock in the crate is the shared
//! `Arc<RwLock<AuthorizedSet>>` — ONE set, two consumers (the
//! [`AdmissionHook`] gating new connections and the sweep killing existing
//! ones), never held across an await.
//!
//! The sweep runs on EVERY poll tick, never only on snapshot change:
//! admission and registry insert are non-atomic, so a connection admitted
//! against the old set in the instant a revoking snapshot lands is invisible
//! to a change-triggered sweep — re-sweeping every tick bounds that exposure
//! to one poll interval (the byzantion/1.1 relay lesson, graduated).
//! Registration also re-checks `contains()` after insert, but the sweep is
//! what is load-bearing. Since byzantion/5.3 the sweep carries a second
//! clause: a registered connection whose SELECTED path transits a relay
//! outside the effective ceiling terminates (`relay_deauthorized`, close 5)
//! — live-path attribution off `MeshConn::path()`, the relay analog of the
//! revocation sweep.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError, RwLock, RwLockWriteGuard};
use std::time::Duration;

use iroh::RelayUrl;
use prost::Message;
use proxenos_ipc::{
    Candidate, CloseCause, ConnSide, IrohTransport, MeshConn, MeshError, MeshId, MeshTransport,
    PathKind, PathMetrics, Registrar,
};
use proxenos_mesh_cert::{
    AuthorizedSet, CapabilityEnvelope, CapabilityEnvelopePayload, CapabilityKey, CertError,
    CertPayload, SignedSnapshot, SnapshotPayload, VerifierPolicy, mint_envelope,
    verify_snapshot_root_signature,
};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::carrier::{CarrierGate, Served};
use crate::coord_server::{
    self, CarrierPolicy, CoordInstallSink, CoordServerState, InstallDisposition,
};
use crate::inference::{self, InferenceHandler};
use crate::keepalive;
use crate::keyfile::{load_capability_key, load_or_create_transport_key};
use crate::presence::{
    ConnHealth, ConnMachine, GoneReason, Input, KeylessEnd, PeerPresence, Thresholds, derive_peer,
};
use crate::relays::{RelayCeiling, effective_relays};
use crate::stoa::{self, StoaHandler, StoaRequest, stoa_request, stoa_response};
use crate::{
    CLOSE_PROTOCOL_ERROR, CLOSE_SHUTDOWN, COORD_ALPN, INFERENCE_ALPN, MeshCallError, PRESENCE_ALPN,
    SSH_AGENT_ALPN, SSH_ALPN, STOA_ALPN,
};

pub(crate) use crate::coord_server::InstalledSnapshot;

/// Keepalive knobs. The config file speaks integer seconds; this API takes
/// [`Duration`]s so hermetic tests run ms-scale.
#[derive(Debug, Clone, Copy)]
pub struct KeepaliveConfig {
    /// Ping cadence (default 10 s — under the QUIC idle timeout, so keepalive
    /// traffic also keeps the QUIC path alive).
    pub interval: Duration,
    /// Consecutive misses at which a connection degrades (default 2).
    pub degraded_misses: u32,
    /// Consecutive misses at which the keepalive verdict fires (default 4).
    pub gone_misses: u32,
}

impl Default for KeepaliveConfig {
    fn default() -> Self {
        Self {
            interval: Duration::from_secs(10),
            degraded_misses: 2,
            gone_misses: 4,
        }
    }
}

/// A statically-configured dial target (`[[mesh.peers]]`). Since
/// byzantion/2.1 the static list is the MANUAL OVERRIDE beside derived
/// dialing (`AuthorizedSet` ∩ the coordinator directory — entries
/// advertising `presence`); a static entry for a peer wins over its derived
/// entry (operator-supplied hints/relay beat directory data). Membership
/// still gates everything: a configured peer outside the set is skipped
/// pre-dial AND refused symmetrically at admission.
#[derive(Debug, Clone)]
pub struct StaticPeer {
    /// The peer's `EndpointId`.
    pub id: MeshId,
    /// The peer's home-relay URL, when it is reachable through a relay.
    pub relay_url: Option<String>,
    /// Direct address hints (LAN / same-host determinism).
    pub hints: Vec<SocketAddr>,
}

/// A configured coordinator (`[[mesh.coordinators]]` — PLURAL from birth;
/// multi-region/sibling agora is designed, deferred). The daemon DIALS
/// coordinators on `proxenos/coord/1` (client-side only — never bound on
/// the daemon endpoint) and feeds fetched snapshots into the ONE install
/// gate beside the file source.
#[derive(Debug, Clone)]
pub struct CoordinatorPeer {
    /// The coordinator's `EndpointId` (an ORDINARY member of the mesh —
    /// admission gates it symmetrically like any peer).
    pub id: MeshId,
    /// The coordinator's home-relay URL, when reached through a relay
    /// (typically agora's own relay half). Absent = LAN coordinator (mDNS
    /// or direct reachability).
    pub relay_url: Option<String>,
    /// Direct address hints (same-host/hermetic determinism — the
    /// StaticPeer precedent). The daemon's `[[mesh.coordinators]]` config
    /// deliberately exposes NO such key: production coordinator addressing
    /// is relay-assisted or LAN-discovered, never operator-listed IPs.
    pub hints: Vec<SocketAddr>,
}

/// Which channel handed bytes to the install gate (log + audit
/// attribution; discriminants append-only — `Publish` joined at
/// byzantion/5.4: an inbound coord publish that installs is the seat's OWN
/// trust-state transition, attributed like the other two sources). The
/// ceiling heal's `"reevaluate"` is NOT one: no channel hands it bytes; it
/// reaches the gate as [`Intake::Reevaluate`] (see [`REEVALUATE_SOURCE`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SnapshotSource {
    File,
    Coordinator,
    Publish,
    /// The seat's own kept list ([`KeptList`]), offered once, at start.
    Kept,
}

/// The `snapshot_installed` source string of the ceiling heal
/// ([`Intake::Reevaluate`], release-readiness T8.3): the seat's OWN installed
/// bytes, re-verified at the same epoch once its clock admits a cert it
/// dropped for the member-cert ceiling. Appended to the `source` set
/// (append-only): on installed rows since T8.3, and on a refused
/// re-evaluate's rejected row since T8 D2(b).
const REEVALUATE_SOURCE: &str = "reevaluate";

/// What the ONE install gate ([`install_snapshot`]) is handed.
#[derive(Debug, Clone, Copy)]
enum Intake<'a> {
    /// Bytes a channel offers: decode, verify, install-iff-greater.
    Offer {
        bytes: &'a [u8],
        source: SnapshotSource,
    },
    /// The same-bytes re-evaluate (release-readiness T8 D2(b)): re-verify the
    /// gate's OWN installed bytes at the gate's clock, so a cert dropped for
    /// the member-cert ceiling is admitted once the clock admits it. It
    /// carries no bytes on purpose: nothing can hand this arm a candidate, so
    /// it can never install anything but what is already installed.
    Reevaluate,
}

impl std::fmt::Display for SnapshotSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl SnapshotSource {
    fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Coordinator => "coordinator",
            Self::Publish => "publish",
            Self::Kept => "kept",
        }
    }
}

/// Consequential mesh lifecycle facts, surfaced for the daemon's audit pump
/// (byzantion/2.1 — the three `mesh.*` kinds). The supervisor itself stays
/// audit-free (no proxenos-audit edge; agora shares this machinery and must
/// never write a seat's chain): the DAEMON consumes this channel and appends
/// kernel-initiated entries (all-None actors) until `Requestor::FleetPeer`
/// threads real attribution (byzantion/phase-3). Absent sender = the events
/// are log-only (the hermetic-test and agora postures).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeshEvent {
    /// A snapshot passed the ONE install gate.
    SnapshotInstalled {
        /// The installed epoch.
        epoch: u64,
        /// Authorized endpoints in the new set.
        members: usize,
        /// The pinned SEC1 anchor it verified against.
        authority_key_sec1: Vec<u8>,
        /// `"file"` | `"coordinator"` | `"publish"` | `"reevaluate"` | `"kept"`
        /// (append-only; `"reevaluate"` = the same-epoch ceiling heal,
        /// `"kept"` = the seat's own kept list, at start).
        source: &'static str,
    },
    /// A candidate was refused (verification failure or rollback).
    SnapshotRejected {
        /// Operational text ("decode: …", "verify: …", "rollback_refused: …").
        reason: String,
        /// `"file"` | `"coordinator"` | `"publish"` | `"reevaluate"` | `"kept"`
        /// (append-only; `"reevaluate"` = a refused same-epoch ceiling heal,
        /// at most one per epoch, with a `decode: …` / `verify: …` reason).
        source: &'static str,
        /// Rejections on this source that were logged but NOT put on the
        /// chain since the previous row (M8/R27 — the emission bound). `0`
        /// is the steady state and encodes to nothing on the wire, so a
        /// throttled deployment's rows are byte-identical to today's.
        suppressed: u32,
    },
    /// A peer left the set. Emitted ONCE per departure: from the install-time
    /// set diff (old ∖ new), or from a same-epoch ceiling heal's diff (a cert
    /// that expired since the install); never per connection.
    PeerRemoved {
        /// The departed `EndpointId`.
        peer: MeshId,
        /// The epoch at which it departed.
        epoch: u64,
    },
}

/// The member list a seat keeps of its own (release-readiness t13/215):
/// without it, a list that came over the mesh is gone at a restart, and a
/// machine it removed is a member again. This crate reads the file at start
/// and sends each installed list; it writes no file, because the standalone
/// agora shares it and keeps nothing (ADR 0020).
pub struct KeptList {
    /// The kept file, read at start beside `snapshot_path`.
    pub path: PathBuf,
    /// Each installed list, byte for byte. One place, the newest wins: an
    /// install never waits for the disk.
    pub installs: watch::Sender<Option<Vec<u8>>>,
}

/// Everything the supervisor needs to start. The daemon builds this from the
/// `[mesh]` config table; tests build it directly with ms-scale knobs.
pub struct MeshConfig {
    /// The pinned SEC1 root public key — REQUIRED readable at startup.
    pub root_pub_path: PathBuf,
    /// The membership snapshot file. May be absent: the supervisor starts on
    /// [`Self::kept_list`]'s list, and without a usable one deny-all (empty
    /// set, epoch 0), and keeps polling.
    pub snapshot_path: PathBuf,
    /// The seat's own kept list ([`KeptList`]). Only the daemon sets it;
    /// `None` reads and keeps nothing.
    pub kept_list: Option<KeptList>,
    /// The transport secret (created 0600 on first startup — see `keyfile`).
    pub transport_key_path: PathBuf,
    /// The seat's OPTIONAL capability signing key (byzantion/3.1 — the
    /// private half of the cert's tag-9 slot; the daemon points this at
    /// `<state_dir>/mesh/capability.key`). Loaded-if-present at startup and
    /// never generated by it (the join step may make one, see `keyfile`);
    /// absent = the outbound-refusal
    /// posture — inbound serving and envelope verification are unaffected
    /// (they read cert slots, not this file).
    pub capability_key_path: PathBuf,
    /// Verifier strictness (no default — every caller states its posture).
    pub policy: VerifierPolicy,
    /// BOOTSTRAP-ONLY relay URLs (byzantion/5.3): the bind posture at
    /// installed epoch 0 — `RelayMode::Custom`, empty → `Disabled` — the
    /// window in which a fresh seat reaches its coordinator. Once a snapshot
    /// installs, the signed relay ceiling (∩ [`Self::relay_selection`])
    /// governs and these are ignored; out-of-ceiling entries are dropped
    /// loudly (`relay_dropped`). Relay names are configuration, never
    /// compiled in.
    pub relay_urls: Vec<String>,
    /// Relay selection by ceremony NAME beneath the signed ceiling
    /// (byzantion/5.3): `None` = all-authorized relays (the transparency
    /// default). Mutable policy BENEATH the ceiling — an unknown name adds
    /// nothing (selection never widens).
    pub relay_selection: Option<Vec<String>>,
    /// The cached entitlement voucher at startup (byzantion/10.5a), read from
    /// `<state_dir>/mesh/voucher.b64` by the daemon BEFORE
    /// [`start`](MeshSupervisor::start) so the very first bind already
    /// carries it — otherwise every restart burns a managed-relay deny until
    /// the first refresh lands. `None` on every non-seat construction and on
    /// a seat that has never fetched one. [`start`](MeshSupervisor::start)
    /// drops it unless it names the pinned root
    /// ([`CachedVoucher`](crate::endpoint::CachedVoucher)).
    pub relay_auth_token: Option<String>,
    /// Host suffixes naming Proxenos-managed relays
    /// (`[mesh.entitlement] managed_suffixes`). The voucher attaches to these
    /// and nowhere else — a BYO relay in the same ceiling never receives it.
    pub managed_relay_suffixes: Vec<String>,
    /// The daemon's voucher-refresh wake channel (byzantion/10.5a, H7): an
    /// `entitlement:` deny on a managed relay sends one nudge so the seat
    /// refetches immediately instead of stalling a full day. Capacity-1 and
    /// `try_send`, so a full channel simply means a refetch is already
    /// pending. `None` = nothing to wake.
    pub entitlement_refresh: Option<mpsc::Sender<()>>,
    /// Keepalive knobs.
    pub keepalive: KeepaliveConfig,
    /// Snapshot poll cadence — the teardown-latency bound (default 5 s,
    /// clamped ≥ 1 s by the daemon). Also the coordinator fetch cadence
    /// (`snapshot_poll_secs` is ONE knob for both sources).
    pub poll_interval: Duration,
    /// The static dial list (the manual override since byzantion/2.1).
    pub static_peers: Vec<StaticPeer>,
    /// Configured coordinators (`[[mesh.coordinators]]`) — may be empty
    /// (the byzantion/1.x file-only posture).
    pub coordinators: Vec<CoordinatorPeer>,
    /// mDNS LAN address lookup under the registry service name
    /// (`lan_discovery`; the daemon defaults it ON when `[mesh]` is
    /// present). Hermetic tests pass `false` — a broadcasting test is a
    /// polluting test.
    pub lan_discovery: bool,
    /// Bind loopback-only (the hermetic-test posture; the daemon always
    /// passes `false`).
    pub loopback_only: bool,
    /// The consequential-event feed (see [`MeshEvent`]). The daemon wires
    /// its audit pump here; `None` = log-only.
    pub events: Option<mpsc::UnboundedSender<MeshEvent>>,
    /// The serving-side stoa dispatch seam (byzantion/3.2). **Fail-closed
    /// binding**: the supervisor offers `proxenos/stoa/1` iff this is `Some`
    /// — no handler, no ALPN, no stoa connections. The daemon injects its
    /// kernel-wrapping handler; every other construction site (agora, the
    /// hermetic helpers) passes `None` and never serves stoa.
    pub stoa_handler: Option<Arc<dyn StoaHandler>>,
    /// Self-publish the `inference` directory service flag (byzantion/4.2 —
    /// `[mesh].serve_inference`). Advisory reachability only, and honest
    /// only beside a configured `stoa_handler` (the flag names a served op);
    /// the publish site requires both.
    pub advertise_inference: bool,
    /// The serving-side inference dispatch seam (byzantion/4.3).
    /// **Fail-closed binding** (the `stoa_handler` precedent): the supervisor
    /// offers `proxenos/inference/1` iff this is `Some` — no handler, no
    /// ALPN, no inference connections. The daemon injects its
    /// serve-core-wrapping handler iff `[mesh].serve_inference` (the same
    /// resolved value as `advertise_inference`, so the bind, the flag, and
    /// the handler can never disagree).
    pub inference_handler: Option<Arc<dyn crate::inference::InferenceHandler>>,
    /// The serving-side ssh admission seam (gortyn/1.1, ADR 0029 —
    /// `[mesh].serve_ssh`, default false). **Fail-closed binding** (the
    /// `stoa_handler` precedent): the supervisor offers `proxenos/ssh/1` iff
    /// this is `Some` — no handler, no ALPN, no `ConnKind::Ssh` connection can
    /// exist, which is what makes the grant sweep's clause unreachable rather
    /// than merely unused on a seat that does not serve ssh.
    ///
    /// Deliberately NOT paired with a directory-service publish: nothing can
    /// dial this plane until gortyn/phase-2 ships the bridge, and advertising a
    /// service no peer can use is an honest-signal violation (the
    /// `advertise_inference` rule, applied to its own absence).
    pub ssh_handler: Option<Arc<dyn crate::ssh::SshHandler>>,
    /// The serving-side mesh agent-forwarding seam (gortyn/4.1, ADR 0029 —
    /// `[mesh].serve_ssh_agent` at gortyn/4.2, default false). **Fail-closed
    /// binding** (the `stoa_handler` precedent): the supervisor offers
    /// `proxenos/ssh-agent/1` iff this is `Some` — no handler, no ALPN, no
    /// serving `ConnKind::SshAgent` connection can exist, which is what makes
    /// the sweep's agent clause unreachable rather than merely unused on a
    /// seat that does not serve.
    ///
    /// Config resolution leaves it `None`; the daemon's `main` wires its
    /// `KernelSshAgentHandler` (gortyn/4.2) iff `[mesh].serve_ssh_agent` is set.
    ///
    /// Deliberately NOT paired with a directory-service publish — see
    /// [`SSH_AGENT_ALPN`](crate::SSH_AGENT_ALPN) on why an `agent` flag is refused
    /// outright rather than deferred.
    pub ssh_agent_handler: Option<Arc<dyn crate::ssh_agent::SshAgentHandler>>,
    /// Serve the embedded coordinator (byzantion/5.4, ADR 0020 —
    /// `[mesh].serve_coordinator`). **Fail-closed binding**: `true` offers
    /// `proxenos/coord/1` and constructs the serving state INSIDE
    /// [`MeshSupervisor::start`] from the supervisor's own Arcs — a plain
    /// bool, deliberately NOT a handler seam (no injection parameter exists
    /// through which the daemon could hand the serving path a store or
    /// audit handle; the ADR 0020 wiring layer). Also self-publishes and
    /// consumes the `coord` directory flag (derived coordinator polling).
    pub serve_coordinator: bool,
    /// The seat's LIVE membership set, optionally supplied by the caller
    /// (gortyn/1.1). `Some` = the daemon owns the `Arc` and hands the
    /// supervisor a clone, so consumers outside this crate — the grant plane's
    /// seat resolution and its enforcement points — read the SAME installed set
    /// the mesh serves against, with no round trip through the supervisor loop
    /// on an authorization path. `None` = the supervisor creates its own, which
    /// is what every pre-gortyn construction site keeps doing.
    ///
    /// **The supervisor stays the ONLY writer.** The install gate takes the
    /// write lock; every other holder reads. Injection changes who allocates
    /// the lock, never who mutates it.
    ///
    /// Sharing it costs no dependency edge, which is the whole reason this is a
    /// field rather than an accessor: `AuthorizedSet` lives in
    /// `proxenos-mesh-cert`, the pure offline trust crate, so a holder gains no
    /// iroh and no transport vocabulary. An accessor would have forced every
    /// consumer to be constructed AFTER `MeshSupervisor::start`, which on a
    /// mesh-less seat means never.
    pub authorized: Option<Arc<RwLock<AuthorizedSet>>>,
}

/// Why [`MeshSupervisor::start`] refused to bring the mesh up. All of these
/// fail daemon startup — mesh present in config means the operator wants it.
#[derive(Debug, thiserror::Error)]
pub enum MeshStartError {
    /// Transport-key custody failed (permissions, malformed file, io).
    #[error(transparent)]
    Keyfile(#[from] crate::keyfile::KeyfileError),
    /// The pinned root public key is unreadable, or (Windows) it or the
    /// directory holding it is not in the daemon's custody.
    #[error("read mesh root public key at {path}: {source}")]
    RootPub {
        /// The configured `root_pub_path`.
        path: String,
        /// The underlying error.
        source: std::io::Error,
    },
    /// The membership snapshot is there but cannot be read (Astra
    /// pre-check): it, or the directory holding it, is not in the daemon's
    /// custody (Windows; Astra review A8-02; an absent snapshot beside a
    /// directory out of custody included), or the read failed. Only an absent
    /// snapshot is no error: the seat boots with none and the first tick
    /// reads the file again.
    #[error("read mesh membership snapshot at {path}: {source}")]
    Snapshot {
        /// The configured `snapshot_path`.
        path: String,
        /// The read's error.
        source: std::io::Error,
    },
    /// The seat's own kept list is there but cannot be read, on the same
    /// terms as the snapshot. Starting without it could go back to an older
    /// list, so the text says what to do before the file is removed.
    #[error(
        "{path}, proxd's own copy of the newest member list, cannot be read ({source}), so \
         proxd does not start. Do not only delete it: this machine could then go back to an \
         older list and accept a removed machine. First put the newest signed member list at \
         {snapshot_path}, then remove this file and start again."
    )]
    KeptList {
        /// The kept file.
        path: String,
        /// The configured `snapshot_path`.
        snapshot_path: String,
        /// The read's error.
        source: std::io::Error,
    },
    /// A configured relay URL does not parse.
    #[error("invalid mesh relay url: {0}")]
    RelayUrl(String),
    /// Binding the mesh endpoint failed.
    #[error(transparent)]
    Bind(#[from] MeshError),
}

/// Which side initiated a supervised connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    WeDialed,
    TheyDialed,
}

impl std::fmt::Display for Direction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WeDialed => write!(f, "we_dialed"),
            Self::TheyDialed => write!(f, "they_dialed"),
        }
    }
}

/// Stable identity of one supervised connection (`ConnId` is a monotone
/// counter — keys are never reused, which makes late events for torn-down
/// connections naturally droppable).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ConnKey {
    pub(crate) peer: MeshId,
    pub(crate) id: u64,
}

/// One advisory directory row (byzantion/4.2 — widened from the presence
/// tuple when the service flags outgrew one bool). Advisory everywhere:
/// derived dialing + the fleet puller's candidate filter, never
/// authorization, admission, or identity.
#[derive(Debug, Clone, Default)]
struct DirEntry {
    /// The peer self-published the `presence` service flag.
    presence: bool,
    /// The peer self-published the `inference` service flag (byzantion/4.2).
    inference: bool,
    /// The peer self-published the `coord` service flag (byzantion/5.4 —
    /// feeds derived coordinator polling, advisory like everything here).
    coord: bool,
    /// The peer's advisory relay URL.
    relay_url: Option<String>,
}

/// What the leaf tasks tell the supervisor loop.
pub(crate) enum Event {
    /// The accept loop admitted an inbound connection.
    Accepted(Candidate),
    /// A dial attempt succeeded.
    Dialed { peer: MeshId, conn: Candidate },
    /// A dial attempt failed (`attempted: false` = skipped pre-dial because
    /// the peer left the set — no backoff growth).
    DialFailed { peer: MeshId, attempted: bool },
    /// A pong matched an outstanding ping.
    Pong { key: ConnKey, rtt: Duration },
    /// A keepalive interval elapsed — emit the periodic `path_report`
    /// telemetry for this connection (byzantion/1.4). Fired on EVERY tick,
    /// unconditionally: never gated on pong state or presence transitions.
    PathReportTick { key: ConnKey },
    /// A keepalive interval elapsed with the previous ping unanswered.
    MissedPing { key: ConnKey },
    /// The peer violated the keepalive protocol (unknown frame kind, or a
    /// frame kind on the wrong stream).
    KeepaliveViolation { key: ConnKey },
    /// The connection closed; the watcher reports the attributed cause.
    Closed { key: ConnKey, cause: CloseCause },
    /// A coordinator client fetched newer snapshot bytes (byzantion/2.1) —
    /// routed into the ONE install gate beside the file source; the
    /// highest valid epoch wins by the install-iff-greater door, no
    /// precedence machinery.
    CoordinatorSnapshot { bytes: Vec<u8> },
    /// A coordinator client's directory query result (advisory — feeds
    /// derived dialing only; NEVER authorization, admission, or identity).
    /// `source` is the coordinator that answered: a listing replaces only
    /// ITS OWN slice of the directory (M8/R29), so with several coordinator
    /// clients the map is no longer whatever the last responder said.
    DirectoryListing {
        source: MeshId,
        entries: Vec<crate::coord::NodeAddr>,
    },
    /// An outbound stoa call (byzantion/3.2 — the daemon's [`crate::StoaClient`]
    /// sends these; op-agnostic since byzantion/4.2): the loop owns the mint
    /// (capability key + installed-set resolution) and spawns the
    /// dial/round-trip leg. `grant_payload` is the capabilities codec's
    /// stable encoding, opaque here (the caller has already performed the
    /// grant-kind pre-check); `ttl_secs` is the op's envelope window (the
    /// typed client methods pin the per-op TTL table).
    StoaCall {
        peer_device_uuid: String,
        grant_payload: Vec<u8>,
        on_behalf_of: String,
        ttl_secs: u64,
        op: stoa_request::Op,
        reply: oneshot::Sender<Result<stoa_response::Body, MeshCallError>>,
    },
    /// A status-snapshot request (byzantion/4.2 — the daemon's
    /// [`crate::PeerStatusClient`] sends these): answered synchronously from
    /// loop-owned state, so presence/RTT/directory data leaves the loop as a
    /// point-in-time copy, never as shared state.
    PeerStatuses {
        reply: oneshot::Sender<Vec<PeerStatus>>,
    },
    /// An outbound inference dial (byzantion/4.3 — the daemon's
    /// [`crate::InferenceClient`] sends these): the loop owns the mint (the
    /// `StoaCall` discipline — the capability key never leaves it) and spawns
    /// the dial leg; the leg registers the connection
    /// (`ConnKind::Inference`, sweep-covered) and hands `(envelope, stream,
    /// conn)` back through the oneshot — `conn` closes the connection when
    /// the request ends. **The loop never pumps inference bytes** — the pump
    /// runs on the client caller's task.
    InferenceDial {
        peer_device_uuid: String,
        grant_payload: Vec<u8>,
        on_behalf_of: String,
        ttl_secs: u64,
        reply: oneshot::Sender<crate::inference::DialReply>,
    },
    /// A stream on an ssh connection was ADMITTED (gortyn/1.1 — the
    /// `serve_ssh_conn` task sends these): the loop records the target service
    /// on the supervised connection, then immediately re-runs retention
    /// against the current grant set. The recheck closes the inverse ordering
    /// with `GrantSetInstalled`: whether the install wake or this event reaches
    /// the loop first, one of them sweeps with the admission recorded.
    SshAdmitted {
        key: ConnKey,
        target_service: String,
    },
    /// A request-scoped leg's connection (a stoa call's or an inference
    /// request's), funneled back for registration: `register()` routes it by
    /// ALPN, so the sweep covers the outbound direction exactly like the
    /// inbound one. The leg has nothing to open a stream on until
    /// `registered` answers with the usable connection (the `outbound` module).
    RequestOutbound {
        conn: Arc<Candidate>,
        /// `Some` once the connection is registered and the current set allows
        /// it: its peer is a member with a capability key, and this seat is not
        /// itself a member without one ([`connection_close`]). `None` means it
        /// has already been closed and removed.
        registered: oneshot::Sender<Option<Arc<dyn MeshConn>>>,
    },
    /// The count of registered `ConnKind::Inference` connections, both
    /// directions — the leak instrument behind
    /// [`crate::InferenceClient::registered_connections`] (test builds only).
    #[cfg(any(test, feature = "test-registry-count"))]
    InferenceConnCount { reply: oneshot::Sender<usize> },
    /// An outbound ssh dial (gortyn/2.1 P2-2 — the daemon's
    /// [`crate::SshClient`] sends these): loop-owned resolution is the
    /// membership lookup plus the address half of the mint with NO mint —
    /// admission authority lives on the TARGET (its plane judges the
    /// dialer's uuid at admission), so the wire carries no envelope. The
    /// loop hands the leg any live cached `WeDialed` ssh conn to the peer
    /// (the registry IS the cache) and spawns the dial leg; a fresh leg asks
    /// the loop to register or coalesce its physical candidate, then hands
    /// `(stream, host_keys)` back through the oneshot. **The loop never pumps
    /// ssh bytes** — the pump
    /// runs on the client caller's task (proxd never terminates SSH).
    SshDial {
        peer_device_uuid: String,
        target_service: String,
        reply: oneshot::Sender<crate::ssh::SshDialReply>,
    },
    /// The ssh dial leg's FRESH physical candidate, funneled back for
    /// canonical selection. The first candidate registers as `ConnKind::Ssh`
    /// in direction `WeDialed`; a concurrent loser receives that Arc instead
    /// and retires itself after proving the canonical opens. Membership and
    /// ceiling sweeps cover the survivor; the grant sweep remains target-side
    /// by direction and never judges it.
    SshOutbound {
        conn: Arc<Candidate>,
        /// The exact cached connection whose `open_stream` failed before
        /// this fresh candidate was dialed. Only pointer identity can prove
        /// that the CURRENT canonical entry is the stale one: a different
        /// fresh leg may have replaced it while this dial was in flight.
        stale: Option<Arc<dyn MeshConn>>,
        /// Completion acknowledgment. `Some` is the ONE registered outbound
        /// ssh connection this leg must use (possibly an earlier cold-dial
        /// winner); `None` means registration failed its current-set check.
        /// Before this fires the leg holds a candidate, which has no stream.
        registered: oneshot::Sender<Option<Arc<dyn MeshConn>>>,
    },
    /// An inbound coord `Publish` (byzantion/5.4 — the embedded
    /// [`CoordInstallSink`] sends these from `serve_conn` tasks): the loop
    /// runs the ONE install gate (`SnapshotSource::Publish`) and, on
    /// install, sweeps IMMEDIATELY (coordinator-source parity); the
    /// disposition rides back to the response frame. Not a registry — a
    /// supervisor-internal message.
    InboundPublish {
        bytes: Vec<u8>,
        reply: oneshot::Sender<InstallDisposition>,
    },
    /// A mesh-status report request (byzantion/6.1 — the daemon's
    /// [`crate::MeshStatusClient`] sends these): answered synchronously from
    /// loop-owned state (the `PeerStatuses` discipline), so the report
    /// leaves the loop as a point-in-time copy, never as shared state. The
    /// body is the tag-98 wire message directly — one assembly, no parallel
    /// report type (the stoa precedent: proto is already the loop's
    /// cross-boundary currency).
    MeshStatus {
        reply: oneshot::Sender<proxenos_proto::ipc::QueryMeshStatusResponse>,
    },
    /// A coordinator client's session edge (byzantion/6.1): tracks whether a
    /// live session exists per target — RAM-only advisory retention for the
    /// status report. Coordinator connections are deliberately NOT registry
    /// entries (their liveness is fetch success), so connectedness reaches
    /// the loop as its own signal.
    CoordinatorSession { id: MeshId, connected: bool },
    /// A freshly fetched entitlement voucher (byzantion/10.5a — the daemon's
    /// [`crate::RelayAuthClient`] sends these): the loop stores it and cycles
    /// every live managed relay so the new token is re-presented, which is
    /// what ratchets the relay's per-slot entitlement horizon.
    SetRelayAuth { token: Option<String> },
    /// The ordered executor finished a [`RelayOp::Rebind`] (byzantion/10.5a
    /// as-built): on `ok` the loop records the credential the fresh endpoint
    /// was bound with and whether it carries a relay posture. Failure leaves
    /// `relay_auth_bound` standing so the next gated deny retries.
    RelayRebound {
        token: Option<String>,
        relay_bound: bool,
        ok: bool,
    },
    /// The daemon's grant-set install gate landed a strictly-newer set
    /// (gortyn/1.1 Chunk D — the daemon's [`crate::GrantSweepClient`] sends
    /// these): the loop sweeps IMMEDIATELY, the snapshot-install parity ADR
    /// 0029 decision 4 promises — a revocation-by-omission must not wait out
    /// a poll tick (the every-tick sweep remains the load-bearing backstop).
    /// Carries nothing: the sweep's retention input is the handler's live
    /// plane state, which the installer already updated before firing this.
    GrantSetInstalled,
    /// The host woke from a sleep of `slept` (proxd's one suspend detector,
    /// through [`HostResumeClient`]). Past [`QUIC_MAX_IDLE`] every peer has
    /// discarded its end of our connections, so the cached outbound ssh and
    /// agent connections are dead by construction
    /// (owed/release-readiness/t13/12).
    HostResumed { slept: Duration },
    /// An allowed signature's key, reported by a serving agent stream
    /// BEFORE the upstream is contacted (gortyn/4.1 — `AgentKeySink`).
    ///
    /// ACKNOWLEDGED, not merely enqueued: the loop records the key against
    /// the connection, re-runs retention against the CURRENT set, and only
    /// then answers `ack`. The `proxenos/ssh/1` admission awaits the send
    /// alone; one oneshot per allowed request buys the stronger order — an
    /// install that overtakes the record cannot leave the connection
    /// unsweepable while a signature is in flight on it.
    SshAgentKeyServed {
        key: ConnKey,
        key_fp: String,
        /// `Ok` once the record is processed and survived the re-check;
        /// `ConnectionGone` when the entry vanished or the re-check closed
        /// it — in which case the request ends with the stream and the
        /// upstream is NEVER contacted.
        ack: oneshot::Sender<Result<(), crate::ssh_agent::AgentKeySinkError>>,
    },
    /// An outbound agent dial (gortyn/4.1 — the daemon's
    /// [`crate::AgentClient`] sends these): the `SshDial` discipline
    /// verbatim, MINUS the mint — authority lives at the key-holding seat,
    /// so the wire carries no envelope. The loop resolves membership, then
    /// hands any live cached `WeDialed` agent conn to a `reuse` leg, or
    /// resolves the address and spawns the peer's one fresh dial leg. **The
    /// loop never drives agent frames** — the caller's task does.
    ///
    /// A `reuse` leg whose connection did not answer sends the request back
    /// through here, once, so its fresh dial is resolved and single-flighted
    /// like any cold one.
    AgentDial {
        peer_device_uuid: String,
        open: crate::ssh_agent::AgentOpen,
        /// The exact cached connection this request already missed on; `None`
        /// on its first pass. The request is never handed it again (pointer
        /// identity), and it is retired only when a fresh one registers.
        stale: Option<Arc<dyn MeshConn>>,
        reply: oneshot::Sender<crate::ssh_agent::AgentDialReply>,
    },
    /// The agent dial leg's FRESH physical candidate, funneled back for
    /// canonical selection (the `SshOutbound` twin). The grant sweep remains
    /// target-side by direction and never judges it.
    AgentOutbound {
        conn: Arc<Candidate>,
        /// The exact connection that failed this request before this event: a
        /// cached one that missed, or a canonical whose `open_stream` failed —
        /// pointer identity is the only proof that the CURRENT canonical
        /// entry is the stale one.
        stale: Option<Arc<dyn MeshConn>>,
        /// Completion acknowledgment. `Some` is the ONE registered outbound
        /// agent connection this leg must use; `None` means registration
        /// failed its current-set check. Before this fires the leg holds a
        /// candidate, which has no stream.
        registered: oneshot::Sender<Option<Arc<dyn MeshConn>>>,
    },
    /// A COLD agent dial leg (one the loop tracked as its peer's single
    /// flight) has finished, whatever its outcome (gortyn/4.6 review F-25).
    AgentDialSettled { peer: MeshId, flight: u64 },
}

/// The agent dials parked behind a peer's one in-flight COLD dial
/// (gortyn/4.6 review F-25). Without it, N simultaneous first crossings to
/// a peer with no cached connection dial N connections, and the key-holding
/// seat refuses those past its per-peer connection bound
/// (`agent-connection-limit`) — WARNing about an honest peer, and failing
/// a step whenever the canonical this seat kept is one it refused.
///
/// A dial that missed on the cached connection joins the same flight: N
/// requests waiting on one that is silent, dead or opens no stream all miss at
/// the same moment, which is the same burst. Each keeps that connection as its
/// `stale` while it is parked, through both ways out: re-run onto the canonical
/// the flight registered, or released to dial by itself when the flight failed.
#[derive(Default)]
struct AgentDialFlights {
    next: u64,
    /// Per peer: the in-flight cold dial's id, and the dials parked behind it.
    by_peer: HashMap<MeshId, (u64, Vec<ParkedAgentDial>)>,
}

struct ParkedAgentDial {
    peer_device_uuid: String,
    open: crate::ssh_agent::AgentOpen,
    stale: Option<Arc<dyn MeshConn>>,
    reply: oneshot::Sender<crate::ssh_agent::AgentDialReply>,
}

/// One peer's advisory status snapshot (byzantion/4.2): everything the fleet
/// puller needs to decide WHOM to pull and how to stamp the view — candidacy
/// inputs only, NEVER authorization (the envelope at serve time and
/// membership at admission stay the only gates).
#[derive(Debug, Clone)]
pub struct PeerStatus {
    /// The peer's device UUID from the CURRENT installed set (canonical
    /// mesh identity — the fleet-view slice key).
    pub device_uuid: String,
    /// The peer's endpoint id (display/log identity).
    pub endpoint_id: MeshId,
    /// Advisory presence: `Up` or `Degraded` over PRESENCE connections
    /// (`Gone` peers report `false`; stoa connections never feed this).
    pub present: bool,
    /// Transport-smoothed round-trip time in milliseconds (the best across
    /// the peer's live presence connections, read from
    /// [`proxenos_ipc::PathMetrics`] at snapshot time). `None` = unmeasured.
    pub rtt_ms: Option<f64>,
    /// Observed path migrations ([`proxenos_ipc::PathMetrics::path_changes`]
    /// — this surface is its recorded in-process consumer; advisory
    /// telemetry, like everything here).
    pub path_changes: u32,
    /// Whether the peer's directory entry advertises the `inference`
    /// service flag (advisory reachability only — the standing directory
    /// invariant; absent from the directory = `false`).
    pub advertises_inference: bool,
}

/// The daemon-facing status handle (byzantion/4.2): a clonable sender into
/// the supervisor loop, obtained from
/// [`MeshSupervisor::peer_status_client`](crate::MeshSupervisor::peer_status_client)
/// between `start` and `run` — the [`crate::StoaClient`] pattern.
#[derive(Clone)]
pub struct PeerStatusClient {
    pub(crate) tx: mpsc::Sender<Event>,
}

impl PeerStatusClient {
    /// A point-in-time status snapshot of every peer with at least one
    /// supervised connection. Fails only when the supervisor stopped.
    pub async fn peers(&self) -> Result<Vec<PeerStatus>, MeshCallError> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Event::PeerStatuses { reply })
            .await
            .map_err(|_| MeshCallError::SupervisorStopped)?;
        rx.await.map_err(|_| MeshCallError::SupervisorStopped)
    }
}

/// The daemon-facing mesh-status handle (byzantion/6.1, ADR 0021): a
/// clonable sender into the supervisor loop, obtained from
/// [`MeshSupervisor::mesh_status_client`](crate::MeshSupervisor::mesh_status_client)
/// between `start` and `run` — the [`PeerStatusClient`] pattern.
#[derive(Clone)]
pub struct MeshStatusClient {
    pub(crate) tx: mpsc::Sender<Event>,
}

impl MeshStatusClient {
    /// The seat's own point-in-time mesh-status report — the tag-98 body
    /// with `enabled = true` (the dispatch side fabricates the mesh-off
    /// shape; a running supervisor IS the enabled state). Fails only when
    /// the supervisor stopped.
    pub async fn status(
        &self,
    ) -> Result<proxenos_proto::ipc::QueryMeshStatusResponse, MeshCallError> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Event::MeshStatus { reply })
            .await
            .map_err(|_| MeshCallError::SupervisorStopped)?;
        rx.await.map_err(|_| MeshCallError::SupervisorStopped)
    }
}

/// The daemon's handle for installing a freshly fetched entitlement voucher
/// (byzantion/10.5a) — the [`MeshStatusClient`] pattern: a thin sender into
/// the loop, no state of its own.
///
/// Fire-and-forget by design. The refresh task has already written the cache
/// file by the time it calls this, so a supervisor that stopped mid-refresh
/// loses only the live cycle, and the next startup binds with the cached token
/// anyway.
#[derive(Clone)]
pub struct RelayAuthClient {
    pub(crate) tx: mpsc::Sender<Event>,
}

impl RelayAuthClient {
    /// Install `token` as the seat's relay credential and cycle live managed
    /// relays so it is re-presented. `None` clears it (the cache was found
    /// unusable) — connections drop back to unauthenticated and the relay
    /// answers with its typed `entitlement:` deny, which is the honest state.
    pub async fn set(&self, token: Option<String>) {
        let _ = self.tx.send(Event::SetRelayAuth { token }).await;
    }
}

/// The daemon's handle for waking the connection sweep when its grant-set
/// install gate lands a strictly-newer set (gortyn/1.1 Chunk D) — the
/// [`RelayAuthClient`] pattern: a thin sender into the loop, no state of its
/// own.
///
/// Fire-and-forget by design. The installer has already swapped the plane's
/// installed set by the time it calls this, so a supervisor that stopped
/// loses only the immediate sweep — and a stopped supervisor holds no live
/// connections to tear down anyway. The every-tick sweep remains the
/// load-bearing backstop either way.
#[derive(Clone)]
pub struct GrantSweepClient {
    pub(crate) tx: mpsc::Sender<Event>,
}

impl GrantSweepClient {
    /// Wake the sweep: a strictly-newer grant set was installed, so a live
    /// connection's coverage may just have been revoked by omission.
    pub async fn grant_set_installed(&self) {
        let _ = self.tx.send(Event::GrantSetInstalled).await;
    }
}

/// The daemon's host-resume handle (owed/release-readiness/t13/12): proxd's
/// suspend detector (`host_clock` in proxenos-daemon) reports each wake, and
/// the loop retires the cached outbound ssh and agent connections a long
/// sleep killed.
#[derive(Clone)]
pub struct HostResumeClient {
    pub(crate) tx: mpsc::Sender<Event>,
}

impl HostResumeClient {
    /// The host just woke from a sleep of `slept`.
    pub async fn host_resumed(&self, slept: Duration) {
        let _ = self.tx.send(Event::HostResumed { slept }).await;
    }
}

/// The QUIC idle timeout every mesh connection runs with: iroh's
/// `QuicTransportConfigBuilder::new` starts from noq's `TransportConfig`
/// default and does not set `max_idle_timeout` (its per-PATH idle timeout is
/// a different knob), `proxenos_ipc::mesh_transport_config` leaves it as it
/// is, and that default is `max_idle_timeout:
/// Some(VarInt(30_000))` (noq-proto `TransportConfig::default`, RFC 9308
/// §3.2; the same in noq-proto 1.3.0 under the vendored iroh 1.2.0 and in
/// 1.4.0 under registry iroh 1.4.1); `quic_max_idle_is_the_vendored_transport_default`
/// (named for the vendor it was written against) fails if an iroh or noq
/// version move changes it. The per-PATH idle timeouts are shorter for direct
/// paths (iroh's `PATH_MAX_IDLE_TIMEOUT`, 15 s; relay paths 30 s), and
/// abandoning a connection's last path closes it, so a connection with no
/// relay path can die after a sleep of 15-30 s, under this bound
/// (owed/release-readiness/t13/24). A peer that hears nothing
/// from us for this long discards the connection, so after a host sleep past
/// it our end of every connection is a corpse that may still look open.
pub(crate) const QUIC_MAX_IDLE: Duration = Duration::from_secs(30);

/// Which protocol a supervised connection negotiated — the byzantion/3.2
/// ALPN routing discriminant. Stoa and inference connections share the
/// registry (the epoch sweep covers them) but carry NO presence machinery:
/// no pinger/attendant, and they never feed presence derivation. Inference
/// connections register BOTH directions (byzantion/4.3 — the sweep must
/// kill a revoked peer's in-flight generation from either side); their
/// liveness story is the protocol-level `InfProgress` heartbeat, never a
/// keepalive pinger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConnKind {
    Presence,
    Stoa,
    Inference,
    /// An inbound embedded-coordinator connection (byzantion/5.4): served
    /// by the shared `coord_server::serve_conn`, registered so the epoch
    /// sweep covers it like everything else; no presence machinery.
    Coord,
    /// A fleet-SSH admission connection (gortyn/1.1, ADR 0029). Constructed
    /// iff `[mesh].serve_ssh` configured a handler; `register` closes it
    /// `ssh-not-served` otherwise. The kind the `ssh-admission`
    /// grant-coverage sweep clause applies to — see `sweep()`.
    Ssh,
    /// A mesh agent-forwarding connection (gortyn/4.1, ADR 0029).
    /// Constructed iff an `SshAgentHandler` was configured; `register` closes it
    /// `agent-not-served` otherwise, and closes one over the per-peer
    /// CONNECTION bound `agent-connection-limit` without registering it. The
    /// kind the `ssh-signing` key-coverage sweep clause applies to.
    SshAgent,
}

/// What a registry entry holds of its connection.
enum Held {
    /// Not yet approved by registration's check: it can be read and closed,
    /// and nothing can serve it or send on it.
    Candidate(Arc<Candidate>),
    /// Approved.
    Usable(Arc<dyn MeshConn>),
}

impl Held {
    fn usable(&self) -> Option<&Arc<dyn MeshConn>> {
        match self {
            Self::Candidate(_) => None,
            Self::Usable(conn) => Some(conn),
        }
    }

    fn path(&self) -> PathMetrics {
        match self {
            Self::Candidate(c) => c.path(),
            Self::Usable(conn) => conn.path(),
        }
    }

    fn close(&self, code: u32, reason: &[u8]) {
        match self {
            Self::Candidate(c) => c.close(code, reason),
            Self::Usable(conn) => conn.close(code, reason),
        }
    }
}

struct SupervisedConn {
    id: u64,
    conn: Held,
    direction: Direction,
    kind: ConnKind,
    machine: ConnMachine,
    /// Target services this connection has ADMITTED (gortyn/1.1) — appended
    /// on `Event::SshAdmitted`, empty on every other kind. The grant sweep's
    /// retention clause re-checks exactly this list, which is why the
    /// granularity is per-admission rather than per-peer: `covered()`'s
    /// `SshAdmission` operation requires a concrete `target_service` and
    /// `binding_covers` is exact membership, so there is no wildcard to ask
    /// with and inventing one would fork the predicate.
    admitted_services: Vec<String>,
    /// Signing keys this connection has SERVED (gortyn/4.1) — appended on
    /// `Event::SshAgentKeyServed`, empty on every other kind. Key granularity
    /// is a consequence, not a preference: `covered_signing_keys` answers
    /// per key, and retention has to be able to spare a connection whose
    /// other keys are still covered.
    ///
    /// Written at ONE place, guarded there (see the `Event::SshAgentKeyServed`
    /// arm). The sweep's agent clause only fires on a non-empty list, so
    /// what keeps agent retention policy off every other kind is that their
    /// lists stay EMPTY — the same structure, and the same load-bearing
    /// half, as `admitted_services`.
    served_keys: Vec<String>,
    /// Cancelled when the SEAT closes this connection (see
    /// [`closed_by_the_seat`]), BEFORE the close is issued — the agent
    /// tenant's close-row input. Closing a connection wakes its streams' reads
    /// first, so a token the serve task cancelled on its own afterwards lost
    /// that race and a sweep's close row read `io`. Every kind carries one;
    /// only the agent serve task holds it.
    seat_closing: CancellationToken,
    /// Advisory only (surfaced in logs beside `PathMetrics`) — never a state
    /// input.
    last_rtt: Option<Duration>,
}

/// Why `peer` may keep no registered connection at `now`, or `None` while it
/// may: the one decision about the peer that registration, the sweep's first
/// clause ([`connection_close`]) and the check at each served request
/// (`crate::carrier`) share.
/// Membership is asked first, so a peer that is out of the set is `revoked`
/// whatever its slot holds.
///
/// The second question is the peer half of the admission hook's keyless rule
/// (`proxenos_ipc::keyless_rule`, coordinator-roles part 1). That rule allows
/// a keyless member one connection, the coordination session this seat dials
/// to it, and that session is the coordinator client's
/// (`crate::coordinator`), which never enters the registry. So no registered
/// connection is exempt.
pub(crate) fn membership_close(set: &AuthorizedSet, peer: &MeshId, now: u64) -> Option<Input> {
    if !set.contains_at(peer, now) {
        Some(Input::Revoked)
    } else if set.is_keyless(peer) {
        Some(Input::Keyless {
            end: KeylessEnd::Peer,
        })
    } else {
        None
    }
}

/// Why the connection to `peer` that `direction` opened may not stay registered
/// at `now`, or `None` while it may: [`membership_close`], and then this seat's
/// own key. A seat that is itself a keyless member (`local`) dials for
/// coordination only, and no registered connection is that, so everything it
/// dialed goes, the cached ssh and ssh-agent connections with it: a cache hit
/// opens a stream on a connection the admission hook never sees again.
/// What a keyed peer dialed in stays. The peer is asked first, so a connection
/// with a keyless member at both ends names the peer. A `local` outside the set
/// is not a keyless member.
fn connection_close(
    set: &AuthorizedSet,
    local: &MeshId,
    peer: &MeshId,
    direction: Direction,
    now: u64,
) -> Option<Input> {
    membership_close(set, peer, now).or_else(|| {
        (direction == Direction::WeDialed && set.is_keyless(local)).then_some(Input::Keyless {
            end: KeylessEnd::Local,
        })
    })
}

/// Whether a connection ending for `reason` was closed by this seat's own
/// hand — a sweep or shutdown — rather than found dead or closed by the peer.
/// The PRD's terminal table gives the two different close rows
/// (`mesh_closed` vs `io`), and this match is where the line is drawn, so a
/// new [`GoneReason`] has to take a side. A keepalive timeout is a DEAD
/// connection the seat only acknowledges: the transport's own verdict, not a
/// decision to end live streams.
fn closed_by_the_seat(reason: &GoneReason) -> bool {
    match reason {
        GoneReason::Revoked
        | GoneReason::Keyless { .. }
        | GoneReason::RelayDeauthorized
        | GoneReason::GrantRevoked
        | GoneReason::LocalShutdown => true,
        GoneReason::KeepaliveTimeout
        | GoneReason::PeerClosed { .. }
        | GoneReason::TransportError(_) => false,
    }
}

#[derive(Default)]
struct RedialState {
    /// Consecutive failed attempts (drives the backoff; reset on success).
    attempt: u32,
    /// A dial task is currently scheduled or in flight.
    inflight: bool,
}

/// A structured observation the endpoint-pair tests assert on instead of
/// scraping tracing output. Mirrors the log events; test-only.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TapEvent {
    Registered {
        peer: MeshId,
        direction: &'static str,
    },
    Closed {
        peer: MeshId,
        reason: String,
    },
    Presence {
        peer: MeshId,
        from: String,
        to: String,
        reason: String,
    },
    /// Mirrors the `path_report` log line's formatted values exactly (the
    /// Display strings are the parsing contract; absent = `"-"`).
    PathReport {
        peer: MeshId,
        direction: &'static str,
        path_kind: &'static str,
        rtt_ms: String,
        relay_url: String,
    },
    /// Mirrors `snapshot_installed{epoch, source}` (byzantion/2.1 — the
    /// coordinator-source attribution the consumer tests assert on).
    SnapshotInstalled {
        epoch: u64,
        source: &'static str,
    },
    /// The directory listing landed (derived-dialing input).
    Directory {
        ids: Vec<MeshId>,
    },
    /// The ceiling reconcile diffed the live relay map (byzantion/5.3):
    /// what it enqueued for the ordered executor, raw URL strings.
    RelayReconciled {
        added: Vec<String>,
        removed: Vec<String>,
    },
    /// The relay credential changed and the managed relays were cycled
    /// (byzantion/10.5a) — the ratchet feed's observation point.
    RelayAuthCycled {
        urls: Vec<String>,
    },
    /// H7 nudged the daemon's voucher refresh for this relay.
    ForcedVoucherRefresh {
        url: String,
    },
    /// A composed out-of-ceiling relay hint was stripped at dial time
    /// (byzantion/5.3) — mirrors the `relay_hint_stripped` WARN.
    RelayHintStripped {
        peer: MeshId,
        url: String,
    },
}

/// One live relay-map operation (byzantion/5.3), enqueued by the ceiling
/// reconcile and drained by run()'s ONE ordered executor task — interleaved
/// per-op spawns could reorder an add/remove pair across installs.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RelayOp {
    /// Insert `url`, carrying the relay credential the core held when it
    /// ENQUEUED the op (byzantion/10.5a) rather than reading a shared token at
    /// drain time — an op is a complete instruction, so a refresh landing
    /// mid-queue can never retro-apply its token to an earlier insert.
    Insert {
        url: RelayUrl,
        auth_token: Option<String>,
    },
    Remove(RelayUrl),
    /// Rebind the WHOLE endpoint with this relay posture (byzantion/10.5a
    /// as-built — the voucher-refresh cure). Rides the same ordered queue as
    /// Insert/Remove so an install landing mid-refresh can never interleave
    /// its map ops across the swap. Carries the complete posture (a complete
    /// instruction, like Insert's token): the executor rebuilds the
    /// `RelayMode` from these, never from shared state at drain time.
    Rebind {
        urls: Vec<String>,
        token: Option<String>,
        suffixes: Vec<String>,
    },
}

/// The supervisor's single-threaded core. Every handler is a synchronous
/// method — the run loop is deliberately anemic, so the deterministic tests
/// drive these directly (no timers, no run loop).
/// The peer-level presence fold's RAM-only retention (byzantion/6.1): the
/// current fold plus the last-transition timestamp, the Gone reason, and the
/// last-sampled path — advisory by the standing presence rules
/// (observation-based, never authorization inputs), reset at restart. Lives
/// PEER-keyed rather than on the registry entries because Gone connections
/// leave the registry, and the status read renders their reason, timestamp,
/// and last path AFTER removal (the offline-demo data).
struct PeerRecord {
    presence: PeerPresence,
    /// When the fold last moved (RFC 3339 on the wire).
    changed_at: time::OffsetDateTime,
    /// The [`crate::presence::GoneReason`] display string — `Some` iff the
    /// fold moved to `Gone` through a terminal input (a member that never
    /// connected has none). The wire vocabulary mirrors `presence.rs`
    /// exactly, append-only.
    gone_reason: Option<String>,
    /// The last `path_report` sample over the peer's PRESENCE connections
    /// (kind + relay URL) — captured where the tick already samples, never a
    /// second probe; survives connection removal.
    last_path: Option<(PathKind, Option<String>)>,
}

/// One relay's RAM-only display health (byzantion/10.5a) — what the tag-98
/// four-field append reports.
///
/// Two independent facts live here. `gated`/`gate_reason` come from the RELAY
/// (its refusal text, sampled off `home_relay_status`); `tier`/`tier_expiry`
/// come from the seat's OWN cached voucher, decoded without verification
/// because the seat pins no issuer key and this is display, not admission.
/// They are folded per-relay rather than per-mesh because they only mean
/// anything where a managed relay is in play — a BYO relay reports tier 0.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct RelayHealth {
    /// The relay refused this seat on entitlement grounds. Set ONLY by the
    /// `entitlement:` prefix — contract resolution 3: this is the one class
    /// that may suggest subscribing, and an `unauthorized:` deny (a stale
    /// snapshot, warming contention) must never be rendered as a billing
    /// problem.
    pub(crate) gated: bool,
    /// The relay's refusal text verbatim, empty when connected. UNTRUSTED
    /// (hardening H8): a semi-trusted BYO relay operator authors it, so the
    /// display layer bounds and classifies it — this crate passes it through
    /// unaltered and asserts nothing about it.
    pub(crate) gate_reason: String,
    /// The cached voucher's tier, 0 = none cached / not a managed relay.
    pub(crate) tier: u32,
    /// The cached voucher's expiry, RFC 3339, empty when there is none.
    pub(crate) tier_expiry: String,
}

/// How a relay's refusal reads, by the frozen 10.2 wire grammar
/// (byzantion/10.5a, contract resolution 3). The prefixes are parsing-stable
/// by ledger 7; an unrecognized string is TRANSIENT, never gated — the seat
/// must not invent a billing claim from an error it does not recognize.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DenyClass {
    /// `entitlement: …` — a billing fact.
    Entitlement,
    /// `unauthorized: …` — membership or warming contention, NOT billing.
    Unauthorized,
    /// Anything else: a transport failure, a proxy error, an unknown string.
    Transient,
}

/// Upper bound on a stored `gate_reason`. The relay authors this text, so it
/// is bounded where it enters the seat rather than only where it is drawn —
/// the app truncates again, harder, for layout (hardening H8).
const GATE_REASON_MAX: usize = 512;

/// H7's floor between forced voucher refreshes, per relay. Long enough that a
/// permanently-unpaid mesh cannot hot-loop the entitlement service, short
/// enough that a paid activation shows up while the operator is still looking
/// at the screen.
const FORCED_REFRESH_MIN_INTERVAL_SECS: u64 = 600;

/// Minimum seconds between endpoint rebinds (byzantion/10.5a as-built) — the
/// voucher-refresh rebind's flap guard, deliberately the same cadence as
/// H7's forced-fetch limiter: the rebind only ever follows a fetch, so the
/// two limiters describe one loop.
const REBIND_MIN_INTERVAL_SECS: u64 = 600;

/// Classify a relay's rendered `last_error`, returning the class and the
/// relay's OWN reason text extracted from iroh's wrapper. Pure and total.
///
/// iroh renders a refusal as `…(The relay denied our authentication
/// (entitlement: voucher expired))`, so the grammar never sits at the head of
/// the string and a `starts_with` would classify every real deny as transient.
/// The search is therefore boundary-anchored: the prefix must begin the string
/// or follow a non-alphanumeric, which keeps `notentitlement:` from matching.
///
/// This is display parsing, not a trust decision. A hostile relay authors its
/// whole refusal and can simply claim any class it likes — that residual is
/// inherent (H8) and is why nothing branches on the result but the UI.
pub(crate) fn classify_deny(rendered: &str) -> (DenyClass, String) {
    for (prefix, class) in [
        ("entitlement:", DenyClass::Entitlement),
        ("unauthorized:", DenyClass::Unauthorized),
    ] {
        if let Some(reason) = extract_reason(rendered, prefix) {
            return (class, reason);
        }
    }
    (DenyClass::Transient, truncate(rendered.trim()))
}

/// Find `prefix` at a token boundary and return from there to the end of the
/// relay's own reason.
fn extract_reason(rendered: &str, prefix: &str) -> Option<String> {
    let mut from = 0;
    while let Some(rel) = rendered[from..].find(prefix) {
        let at = from + rel;
        let boundary = !rendered[..at]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric);
        if boundary {
            return Some(truncate(reason_body(&rendered[at..])));
        }
        from = at + prefix.len();
    }
    None
}

/// The relay's reason ends at the `)` that closes iroh's wrapper — but the
/// frozen grammar itself contains parens (`entitlement: invalid voucher
/// (malformed)`), so the scan is balanced: only an UNMATCHED `)` terminates.
fn reason_body(tail: &str) -> &str {
    let mut depth = 0usize;
    for (i, c) in tail.char_indices() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => return tail[..i].trim_end(),
            ')' => depth -= 1,
            _ => {}
        }
    }
    tail.trim_end()
}

/// Bound at a char boundary — the reason is remote-supplied and need not be
/// ASCII, so slicing by byte index would panic.
fn truncate(s: &str) -> String {
    if s.len() <= GATE_REASON_MAX {
        return s.to_string();
    }
    let end = (0..=GATE_REASON_MAX)
        .rev()
        .find(|i| s.is_char_boundary(*i))
        .unwrap_or(0);
    s[..end].to_string()
}

pub(crate) struct SupervisorCore {
    transport: Arc<IrohTransport>,
    /// What turns this transport's candidates, accepted or dialed, into
    /// connections a task can serve and a leg can send on.
    /// [`register`](Self::register) is its one user.
    registrar: Registrar,
    authorized: Arc<RwLock<AuthorizedSet>>,
    root_pub: Vec<u8>,
    policy: VerifierPolicy,
    keepalive: KeepaliveConfig,
    static_peers: Vec<StaticPeer>,
    /// This endpoint's own id — derived dialing must never self-dial.
    local_id: MeshId,
    /// The advisory directory, keyed by the COORDINATOR that supplied each
    /// slice (M8/R29) and then by peer. A listing replaces only its own
    /// source's slice: with N > 1 coordinator clients — static
    /// `[[mesh.coordinators]]` entries AND every byzantion/5.4 derived
    /// target — a single `self.directory = …` made the whole map whatever
    /// the last responder said, on its own poll interval, so one lagging or
    /// hostile coordinator could blank every other's rows. Consequence was
    /// always churn/availability, never authority (membership gates at dial
    /// and at admission), which is why this is a bounded map rather than a
    /// trust decision. `BTreeMap` so the union below is deterministic.
    directory: BTreeMap<MeshId, HashMap<MeshId, DirEntry>>,
    /// Retained for the coordinator clients (fetch claims + the
    /// send-me-yours answer). Written ONLY by `try_install` on success.
    installed: Arc<RwLock<InstalledSnapshot>>,
    /// The seat's relay ceiling (byzantion/5.3) — written ONLY by the install
    /// gate; read by the dial filter, the sweep clause, and the coordinator
    /// clients (dial-hint filter + self-publish derivation).
    ceiling: Arc<RwLock<RelayCeiling>>,
    /// Operator relay selection by NAME beneath the ceiling (`None` =
    /// all-authorized; never widens).
    relay_selection: Option<Vec<String>>,
    /// Into run()'s ordered relay-op executor (byzantion/5.3).
    relay_ops: mpsc::UnboundedSender<RelayOp>,
    /// Whether the endpoint bound WITH a relay posture (`RelayMode::Custom`).
    /// Bound `Disabled`, iroh constructs no relay transport, so a later 0→n
    /// ceiling growth stages until rebind (the recorded floor).
    relay_transport_bound: bool,
    /// What this seat's own ops have put in the endpoint's live relay map —
    /// the reconcile's diff base (bind-time contents, then maintained per
    /// install).
    relay_map_belief: Vec<RelayUrl>,
    /// The cached entitlement voucher, base64url (byzantion/10.5a). Written
    /// by [`set_relay_auth`](Self::set_relay_auth) from the daemon's refresh
    /// task; read when composing a relay insert and when folding the tier
    /// badge. `None` = no voucher cached — the LAN-only, BYO, and
    /// never-subscribed postures all sit here and make no HTTP call.
    relay_auth: Option<String>,
    /// The credential the LIVE endpoint was (re)bound with — the rebind
    /// trigger's comparison base (byzantion/10.5a as-built). Distinct from
    /// [`relay_auth`](Self::relay_auth) because iroh resolves a relay's
    /// `auth_token` once, at actor creation: a fresher cached voucher is
    /// unpresentable until a rebind, and this field is how the trigger knows
    /// one is pending. Updated ONLY by [`Event::RelayRebound`] (rebind
    /// completion), never optimistically — a failed rebind must leave the
    /// difference standing so the next gated deny retries.
    relay_auth_bound: Option<String>,
    /// When the last endpoint rebind was enqueued (unix secs) — the
    /// [`REBIND_MIN_INTERVAL_SECS`] limiter's base. A rebind drops every
    /// live connection on the seat, so a broken credential loop must not
    /// flap the endpoint.
    last_rebind_at: u64,
    /// Host suffixes naming Proxenos-managed relays (`[mesh.entitlement]
    /// managed_suffixes`). Empty = the voucher attaches nowhere, which is the
    /// fail-closed reading — see [`RelayAuth`](crate::endpoint::RelayAuth).
    managed_suffixes: Vec<String>,
    /// RAM-only per-relay display health (byzantion/10.5a) — the tag-98
    /// four-field append's source. Advisory by the standing presence rules:
    /// observation-based, reset at restart, NEVER an authorization input. The
    /// relay's refusal text is remote-supplied and is classified for display
    /// only.
    relay_health: HashMap<RelayUrl, RelayHealth>,
    /// H7's forced-refresh rate limiter: the last unix second at which an
    /// `entitlement:` deny on this relay nudged the daemon's fetch task.
    /// Bounded to the relays this seat has actually sampled.
    forced_refresh_at: HashMap<RelayUrl, u64>,
    /// The daemon's voucher-refresh wake channel (byzantion/10.5a, H7).
    /// `None` = no entitlement configured, or a construction (agora, the
    /// hermetic helpers) with no fetch task to wake.
    entitlement_refresh: Option<mpsc::Sender<()>>,
    /// `relay_hint_stripped` dedup — once per (peer, epoch); pruned to the
    /// current epoch at each install.
    stripped_hint_warned: HashSet<(MeshId, u64)>,
    /// The consequential-event feed (None = log-only).
    events: Option<mpsc::UnboundedSender<MeshEvent>>,
    /// The serving-side stoa dispatch seam (byzantion/3.2). `Some` iff the
    /// stoa ALPN is bound — fail-closed by construction (`start` offers the
    /// ALPN iff a handler is configured).
    stoa_handler: Option<Served<dyn StoaHandler>>,
    /// The serving-side inference dispatch seam (byzantion/4.3). `Some` iff
    /// the inference ALPN is bound — the same fail-closed construction.
    inference_handler: Option<Served<dyn InferenceHandler>>,
    /// The serving-side ssh admission seam (gortyn/1.1). `Some` iff the ssh
    /// ALPN is bound — the same fail-closed construction. Read by `register`
    /// AND by the grant clause of `sweep()`, which is what keeps admission and
    /// retention on one injected object rather than two that can disagree.
    ssh_handler: Option<Served<dyn crate::ssh::SshHandler>>,
    /// The serving-side agent seam (gortyn/4.1). `Some` iff the agent ALPN
    /// is bound — the same fail-closed construction. Read by `register` AND
    /// by the agent clause of `sweep()`, which is what keeps the open
    /// verdict and key retention on one injected object rather than two that
    /// can disagree (the `SshHandler` two-methods-one-trait reasoning).
    ssh_agent_handler: Option<Served<dyn crate::ssh_agent::SshAgentHandler>>,
    /// The per-PEER agent stream bound, one entry per peer with at least one
    /// registered agent connection (gortyn/4.1).
    ///
    /// It lives HERE and not on a connection because the bound is per peer
    /// ACROSS connections: `register()` pushes connections uncapped and a
    /// serve loop sees only its own, so nothing below this level can count
    /// them. Created at the first agent registration for a peer and dropped
    /// once its last agent connection has deregistered AND no serve task
    /// still holds the counter (`prune_agent_slots`), so the map is bounded
    /// by membership rather than by traffic, and a reconnecting peer finds
    /// the counter — and the TURN — its old connection's streams still hold.
    agent_slots: HashMap<MeshId, Arc<crate::ssh_agent::AgentPeerSlots>>,
    /// What each member may have under way here in inference requests, over all the
    /// connections it dialed.
    inference_rooms: inference::MemberRooms,
    /// Cold agent dials: one in flight per peer, the rest parked behind it.
    agent_dial_flights: AgentDialFlights,
    /// The embedded coordinator's serving state (byzantion/5.4, ADR 0020).
    /// `Some` iff the coord ALPN is bound — the same fail-closed
    /// construction, built in `start()` over the supervisor's own Arcs
    /// (never injected).
    coord: Option<Arc<CoordServerState>>,
    /// One derived coordinator client per directory-learned serving member
    /// (byzantion/5.4): reconciled every tick against membership ∩
    /// directory-`coord`; the token cancels a client whose target stops
    /// qualifying. Static `[[mesh.coordinators]]` clients are NOT here —
    /// they spawn once in `run()` and always win a conflict.
    coord_clients: HashMap<MeshId, CancellationToken>,
    /// The static coordinator ids (the derived reconcile's exclusion set —
    /// a static entry always wins its derived twin).
    static_coordinator_ids: HashSet<MeshId>,
    /// What the lapse report has already said for the INSTALLED epoch
    /// (`future/0120`): one WARN per lapsed member, one ERROR when every other
    /// member has lapsed. A member back in window (a clock stepped backwards)
    /// is forgotten, so its next lapse reports again. Cleared when the epoch
    /// moves.
    lapse_reported: LapseReported,
    /// The seat's self-published directory services (composed in `start()`
    /// — `run()`'s session publishes and the serving-directory self-seed
    /// share it).
    services: Vec<String>,
    /// The poll cadence (derived coordinator clients fetch at it — the ONE
    /// knob, like the static clients).
    poll_interval: Duration,
    /// `run()`'s shutdown token, set at loop entry — derived coordinator
    /// clients spawn under child tokens of it. `None` = the loop is not
    /// running (deterministic-test posture): the reconcile spawns nothing.
    coord_shutdown: Option<CancellationToken>,
    /// The seat's capability signing key (byzantion/3.1 custody; the
    /// byzantion/3.2 outbound mint's source). `None` = the outbound-refusal
    /// posture — inbound serving and envelope verification are unaffected.
    capability_key: Option<CapabilityKey>,
    /// The configured keyfile path — named in the outbound refusal so the
    /// operator knows exactly what to provision (the phase-3 rider).
    capability_key_path: PathBuf,
    registry: HashMap<MeshId, Vec<SupervisedConn>>,
    /// The peer-level presence fold + its byzantion/6.1 retentions (see
    /// [`PeerRecord`]).
    last_presence: HashMap<MeshId, PeerRecord>,
    /// Coordinator targets with a live client session (byzantion/6.1 —
    /// advisory; fed by [`Event::CoordinatorSession`] edges from the client
    /// tasks). Presence in the set IS connectedness; entries prune with
    /// their derived clients.
    coordinator_sessions: HashSet<MeshId>,
    redial: HashMap<MeshId, RedialState>,
    last_snapshot_bytes: Option<Vec<u8>>,
    /// [`InstallGate::reevaluate_refused`]. The core's own: only a
    /// re-evaluate reads or writes it, and the boot install only offers.
    reevaluate_refused: Mutex<Option<u64>>,
    /// [`InstallGate::floor`], set once, at start.
    snapshot_floor: u64,
    /// [`KeptList::installs`]; `None` keeps nothing.
    keep_installs: Option<watch::Sender<Option<Vec<u8>>>>,
    /// The R27 emission bound on `snapshot_rejected` audit rows. Loop-owned;
    /// the `Mutex` is the shape [`InstallGate`] wants (uncontended in
    /// practice — every install runs on the supervisor task).
    rejection_throttle: Mutex<RejectionThrottle>,
    next_conn_id: u64,
    tx: mpsc::Sender<Event>,
    tasks: JoinSet<()>,
    #[cfg(test)]
    tap: Option<mpsc::UnboundedSender<TapEvent>>,
    /// Connection tasks that have begun to run ([`serve`](Self::serve)).
    #[cfg(test)]
    serving_started: Arc<std::sync::atomic::AtomicUsize>,
}

/// Entries one coordinator's directory listing may contribute (M8/R29). A
/// listing is remote-supplied and had no bound of any kind; the directory is
/// advisory throughout (membership gates at dial AND at admission), so the
/// cap only has to keep a listing from being a memory lever. Generous against
/// any real fleet, which is bounded by the phone-rooted membership snapshot.
const MAX_DIRECTORY_ENTRIES_PER_LISTING: usize = 512;

/// Rejection rows one source may put on the durable audit chain between two
/// refills — a refill is one supervisor poll tick (M8/R27).
///
/// Small on purpose: a rejection is a forensic breadcrumb, not a metric, and
/// the file source — the only one an operator drives — is already tick-deduped
/// upstream. At the default 5 s poll interval the sustained ceiling is
/// 4 rows / 5 s / source, i.e. bounded by the POLL INTERVAL instead of by the
/// sender's bandwidth, which is the whole point; the unconditional
/// `tracing::warn` still reports every single refusal.
///
/// Public because the cross-persona install-gate parity suite in
/// `proxenos-agora` asserts against it exactly — a fuzzy "at least one row"
/// assertion there would stop pinning the bound.
pub const REJECTION_ROWS_PER_SOURCE_PER_TICK: u32 = 4;

/// What [`RejectionThrottle::admit`] decided for one refusal.
#[derive(Debug, PartialEq, Eq)]
enum Emission {
    /// Put a row on the chain, carrying the rows suppressed since the last
    /// emitted one so the chain never under-reports silently.
    Emit {
        /// Rejections suppressed on this source since the previous row.
        suppressed: u32,
    },
    /// Log only — the chain keeps what it already has.
    Silent,
}

/// Per-source budget for [`RejectionThrottle`].
#[derive(Debug)]
struct SourceBudget {
    /// Fingerprint of the last EMITTED `(candidate bytes, reason)` pair.
    last: Option<u64>,
    /// Emissions left before the next refill.
    remaining: u32,
    /// Rejections suppressed since the last emitted row.
    suppressed: u32,
}

impl Default for SourceBudget {
    fn default() -> Self {
        Self {
            last: None,
            remaining: REJECTION_ROWS_PER_SOURCE_PER_TICK,
            suppressed: 0,
        }
    }
}

/// Bounds the durable audit rows a snapshot flood can append — AT THE SHARED
/// GATE, not per caller (M8/R27).
///
/// Every refused candidate used to append one hash-chained SQLite row through
/// `proxenos-daemon`'s `audit_pump`, and TWO of the gate's sources are
/// remote-driven and unbounded: `coordinator::session` re-runs `poll_once` on
/// every server-pushed `Notify`, and `coord_server::serve_conn` serves one
/// `dispatch` per stream forever. A member publishing garbage, or a
/// coordinator answering `Newer{garbage}`, therefore drove one row per round
/// trip at wire rate — and `proxenos-audit`/`proxenos-store` have no
/// retention, prune or vacuum path at all, so that is a permanent disk fill
/// plus a growing `verify_chain` full-scan cost.
///
/// Only the FILE source was safe, via `on_tick`'s `last_snapshot_bytes`
/// dedup. This generalises exactly that shape to all three:
///
/// - a **hash memo** per source, so identical garbage re-sent (the common
///   accidental case: a coordinator stuck on one corrupt artifact) costs ONE
///   row, not one per round trip; and
/// - a **budget** that refills on the supervisor tick, so distinct garbage
///   cannot outrun the memo. Tick-driven rather than wall-clock so the bound
///   is deterministic and testable without a sleeping test.
///
/// The `tracing::warn` at each refusal site stays UNCONDITIONAL: log volume
/// is cheap, the hash chain is not.
///
/// Placed on this gate deliberately — it is the one place every MESH source
/// passes through. It does NOT reach the grant plane.
/// `GrantSetSource::{Coordinator, Publish}`
/// (`proxenos-daemon/src/grants/install.rs`) are `#[allow(dead_code)]`
/// placeholders today, so the grant plane adds no remote-driven append yet;
/// but `install_grant_set` is a separate gate in another crate that shares no
/// code with this one, so when gortyn/2-3 wires those paths R27 arrives there
/// verbatim on three more append-only kinds and this memo-plus-budget has to
/// be built again at that gate. Recorded at the enum and in
/// `docs/future/0077`.
#[derive(Debug, Default)]
struct RejectionThrottle {
    file: SourceBudget,
    coordinator: SourceBudget,
    publish: SourceBudget,
    kept: SourceBudget,
}

impl RejectionThrottle {
    fn slot(&mut self, source: SnapshotSource) -> &mut SourceBudget {
        match source {
            SnapshotSource::File => &mut self.file,
            SnapshotSource::Coordinator => &mut self.coordinator,
            SnapshotSource::Publish => &mut self.publish,
            SnapshotSource::Kept => &mut self.kept,
        }
    }

    /// Decide whether this refusal earns a chain row.
    fn admit(&mut self, source: SnapshotSource, bytes: &[u8], reason: &str) -> Emission {
        // A 64-bit non-cryptographic fingerprint is the right strength here:
        // a collision suppresses one FORENSIC row (the install itself still
        // failed closed, and the `suppressed` counter still counts it), while
        // retaining the candidate bytes per source would hand the flooder a
        // memory lever instead of a disk one.
        let fingerprint = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            bytes.hash(&mut h);
            reason.hash(&mut h);
            h.finish()
        };
        let slot = self.slot(source);
        if slot.last == Some(fingerprint) || slot.remaining == 0 {
            slot.suppressed = slot.suppressed.saturating_add(1);
            return Emission::Silent;
        }
        slot.remaining -= 1;
        slot.last = Some(fingerprint);
        Emission::Emit {
            suppressed: std::mem::take(&mut slot.suppressed),
        }
    }

    /// Refill every source's budget — once per supervisor poll tick. The
    /// `suppressed` tallies deliberately survive: they belong to the next
    /// emitted row, whenever that is.
    fn refill(&mut self) {
        for slot in [
            &mut self.file,
            &mut self.coordinator,
            &mut self.publish,
            &mut self.kept,
        ] {
            slot.remaining = REJECTION_ROWS_PER_SOURCE_PER_TICK;
        }
    }
}

/// The ONE install gate's borrowed context: shared by
/// [`SupervisorCore::try_install`] and the boot install in
/// [`MeshSupervisor::start`], which since byzantion/5.3 runs BEFORE bind so
/// the bind posture can derive from the installed relay ceiling.
struct InstallGate<'a> {
    authorized: &'a RwLock<AuthorizedSet>,
    installed: &'a RwLock<InstalledSnapshot>,
    ceiling: &'a RwLock<RelayCeiling>,
    relay_selection: Option<&'a [String]>,
    root_pub: &'a [u8],
    policy: VerifierPolicy,
    events: Option<&'a mpsc::UnboundedSender<MeshEvent>>,
    /// The R27 emission bound. Shared with the boot install so a corrupt
    /// snapshot file cannot double-report across the boot/tick seam.
    throttle: &'a Mutex<RejectionThrottle>,
    /// The installed epoch whose re-evaluate refused: never retried until a
    /// newer install, so a refusal costs one WARN, not one per tick.
    reevaluate_refused: &'a Mutex<Option<u64>>,
    /// The epoch of the newest list the root signed that the start found
    /// ([`BootLists`]). An offer below it is a rollback from every source,
    /// also while no set is installed: a seat whose newest list was refused
    /// must not take an older one. `0` = nothing found.
    floor: u64,
    /// Where an installed offer's bytes go to be kept ([`KeptList`]).
    keep: Option<&'a watch::Sender<Option<Vec<u8>>>>,
}

/// What a start does with `snapshot_path`'s bytes and the kept list's.
struct BootLists<'a> {
    /// The lists the root did not sign. The gate refuses each with its WARN
    /// and its row, as it always has, so neither file fails in silence.
    unsigned: Vec<(&'a [u8], SnapshotSource)>,
    /// The ONE newest list the root signed, with its epoch: the only signed
    /// one offered, and the run's [`InstallGate::floor`].
    newest: Option<(&'a [u8], SnapshotSource, u64)>,
    /// The epoch of the file's list, when the kept one is used instead: older,
    /// or the same with other bytes.
    passed_over: Option<u64>,
    /// Whether this start's install from `snapshot_path` replaces the kept
    /// file. A kept file the root did not sign stands, so its WARN returns at
    /// every start until a newer list arrives; except one that names another
    /// root (a re-root), which is of no more use.
    keep_file_install: bool,
}

impl<'a> BootLists<'a> {
    /// Signature first, epoch second: an old root's list never wins, whatever
    /// its epoch. No clock and no policy is read here, so a list the gate then
    /// refuses still counts as the newest.
    fn choose(file: Option<&'a [u8]>, kept: Option<&'a [u8]>, root_pub: &[u8]) -> Self {
        let signed = |bytes: &'a [u8]| {
            let epoch = SignedSnapshot::decode(bytes)
                .map_err(|_| CertError::BadPayload)
                .and_then(|s| verify_snapshot_root_signature(&s, root_pub))
                .map(|payload| payload.epoch);
            (bytes, epoch)
        };
        let mut lists = Self {
            unsigned: Vec::new(),
            newest: None,
            passed_over: None,
            keep_file_install: true,
        };
        match file.map(signed) {
            Some((bytes, Ok(epoch))) => lists.newest = Some((bytes, SnapshotSource::File, epoch)),
            Some((bytes, Err(_))) => lists.unsigned.push((bytes, SnapshotSource::File)),
            None => {}
        }
        match kept.map(signed) {
            Some((bytes, Ok(epoch))) => match lists.newest {
                // The same bytes are the file's, and are kept already.
                Some((from_file, ..)) if from_file == bytes => lists.keep_file_install = false,
                Some((_, _, from_file)) if from_file > epoch => {}
                // Other bytes at the same epoch are the kept list's: the
                // running gate refuses such a file too.
                from_file => {
                    lists.passed_over = from_file.map(|(.., e)| e);
                    lists.newest = Some((bytes, SnapshotSource::Kept, epoch));
                }
            },
            Some((bytes, Err(e))) => {
                lists.unsigned.push((bytes, SnapshotSource::Kept));
                lists.keep_file_install = e == CertError::SnapshotAuthorityMismatch;
            }
            None => {}
        }
        lists
    }
}

/// Route one refusal through the R27 throttle and onto the event feed.
/// The caller's `tracing::warn` is unconditional and happens first.
fn emit_rejection(gate: &InstallGate<'_>, bytes: &[u8], source: SnapshotSource, reason: String) {
    let verdict = gate
        .throttle
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .admit(source, bytes, &reason);
    if let Emission::Emit { suppressed } = verdict
        && let Some(tx) = gate.events
    {
        // An unbounded send fails only when the daemon-side receiver is gone
        // (shutdown); nothing to do but keep running.
        let _ = tx.send(MeshEvent::SnapshotRejected {
            reason,
            source: source.as_str(),
            suppressed,
        });
    }
}

/// Decode + verify + install-iff-greater — the ONE install gate; the file
/// source, the coordinator source, the byzantion/5.4 inbound-publish
/// source, and the byzantion/5.3 boot install all land here as an
/// [`Intake::Offer`] (highest valid epoch wins by construction; no
/// precedence machinery). A hard verification `Err` keeps the installed set
/// (fail closed); a byte-identical re-submission is the idempotent
/// [`AlreadyCurrent`] arm (byzantion/5.4 — emits NOTHING: no event, no log;
/// a re-publish of current state is not an error and not a rollback); an
/// equal-or-lower epoch is refused — the untrusted snapshot channel cannot
/// replay stale state to un-revoke (the caller-owned byzantion/1.2
/// contract). On success the relay ceiling (authorized ∩ selected) is
/// recomputed in the same pass — membership and the ceiling can never skew
/// (the snapshot's one-signature atomicity, carried through). Returns the
/// disposition (the shared vocabulary the install-gate parity suite pins).
///
/// [`Intake::Reevaluate`] is the gate's same-bytes mode (release-readiness
/// T8 D2(b), the ceiling heal): while the installed set holds a cert dropped
/// for the member-cert ceiling that `now` would admit
/// ([`AuthorizedSet::ceiling_heal_due`]), it re-verifies the INSTALLED bytes
/// at `now` and commits the result at the unchanged epoch, audited
/// `snapshot_installed{source=reevaluate}`. The result is the set a fresh
/// boot at `now` builds from those bytes — including the drop of a cert that
/// EXPIRED since the install. Not an install-iff-greater exception for new
/// bytes: the arm takes none, and it commits only while the installed bytes
/// are byte-identical to the ones it verified. Not due, or latched, is the
/// silent [`AlreadyCurrent`] a re-offer of those bytes would get; a refused
/// rebuild keeps the set, WARNs, and latches its epoch until a newer
/// install. A healed cert colliding on a binding (or bytes that no longer
/// decode) also emits ONE `snapshot_rejected{source=reevaluate}` row per
/// epoch, outside the R27 budget, with the offer's `decode: …` / `verify: …`
/// reason; skewed slots (an internal defect) write no row.
///
/// `now` is the gate's clock for every cert-validity check (the caller's
/// `now_unix()` in production; injected in the tests).
///
/// [`AlreadyCurrent`]: InstallDisposition::AlreadyCurrent
fn install_snapshot(gate: InstallGate<'_>, intake: Intake<'_>, now: u64) -> InstallDisposition {
    // `heal_epoch` is the epoch a re-evaluate found heal-due; its bytes are
    // read as one pair with that epoch, and it commits and latches only at
    // that epoch — the relay's shape (`AgoraState::gate`), where installs
    // race; here every install runs on the supervisor task.
    let (bytes, source, heal_epoch): (Cow<'_, [u8]>, Option<SnapshotSource>, u64) = match intake {
        Intake::Offer { bytes, source } => (Cow::Borrowed(bytes), Some(source), 0),
        Intake::Reevaluate => {
            let epoch = {
                let set = gate
                    .authorized
                    .read()
                    .unwrap_or_else(PoisonError::into_inner);
                if !set.ceiling_heal_due(now) {
                    return InstallDisposition::AlreadyCurrent { epoch: set.epoch() };
                }
                set.epoch()
            };
            if *gate
                .reevaluate_refused
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                == Some(epoch)
            {
                return InstallDisposition::AlreadyCurrent { epoch };
            }
            let installed = gate
                .installed
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            match &installed.bytes {
                Some(bytes) if installed.epoch == epoch => (Cow::Owned(bytes.clone()), None, epoch),
                _ => {
                    return InstallDisposition::AlreadyCurrent {
                        epoch: installed.epoch,
                    };
                }
            }
        }
    };
    // An offer's refusal goes through the R27 throttle onto the event feed. A
    // re-evaluate's goes straight onto it (operator ruling, 2026-10-21):
    // nothing remote drives it, and its latch bounds it to one row per epoch.
    let refuse = |reason: String| {
        match source {
            Some(source) => emit_rejection(&gate, &bytes, source, reason.clone()),
            None => {
                tracing::warn!(target: "mesh", epoch = heal_epoch, %reason, "snapshot_reevaluate_refused");
                *gate
                    .reevaluate_refused
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = Some(heal_epoch);
                if let Some(tx) = gate.events {
                    // An unbounded send fails only when the daemon-side
                    // receiver is gone (shutdown).
                    let _ = tx.send(MeshEvent::SnapshotRejected {
                        reason: reason.clone(),
                        source: REEVALUATE_SOURCE,
                        suppressed: 0,
                    });
                }
            }
        }
        InstallDisposition::Invalid { reason }
    };
    let snapshot = match SignedSnapshot::decode(&*bytes) {
        Ok(s) => s,
        Err(e) => {
            if let Some(source) = source {
                tracing::warn!(target: "mesh", error = %format!("decode: {e}"), source = %source, "snapshot_rejected");
            }
            return refuse(format!("decode: {e}"));
        }
    };
    let candidate = match AuthorizedSet::from_snapshot(&snapshot, gate.root_pub, now, gate.policy) {
        Ok(c) => c,
        Err(e) => {
            if let Some(source) = source {
                tracing::warn!(target: "mesh", error = %e, source = %source, "snapshot_rejected");
            }
            return refuse(format!("verify: {e}"));
        }
    };
    let Some(source) = source else {
        // The re-evaluate's decision, under the same guard as an offer's
        // epoch compare: the bytes it verified must still be the installed
        // bytes (a byte compare, never an epoch compare), at the same epoch.
        let cur = gate
            .authorized
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let still_installed = gate
            .installed
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .bytes
            .as_deref()
            == Some(&*bytes);
        if !still_installed || cur.epoch() != heal_epoch {
            // A newer install landed since the reads; it verified at its own
            // clock, so there is nothing left to heal.
            return InstallDisposition::AlreadyCurrent { epoch: cur.epoch() };
        }
        // The installed bytes ARE the installed epoch's: bytes that verify to
        // another epoch mean the bytes slot skewed from its own epoch (a set
        // whose epoch differs from `installed.epoch` already returned
        // `AlreadyCurrent` at the pair read), and the heal must not paper over
        // it. An internal-defect state, so it WARNs and latches WITHOUT a row: the
        // rejected rows keep to the offer's reasons (operator ruling,
        // 2026-10-21).
        if candidate.epoch() != cur.epoch() {
            let (current, cand) = (cur.epoch(), candidate.epoch());
            drop(cur);
            let reason = format!("epoch skew: installed={current} candidate={cand}");
            tracing::warn!(target: "mesh", epoch = heal_epoch, %reason, "snapshot_reevaluate_refused");
            *gate
                .reevaluate_refused
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(heal_epoch);
            return InstallDisposition::Invalid { reason };
        }
        let epoch = commit_candidate(&gate, cur, candidate, &bytes, REEVALUATE_SOURCE);
        return InstallDisposition::Installed { epoch };
    };
    // Byte-identical to the installed snapshot: idempotent, silent (the
    // verify-first order mirrors `AgoraState::install` — parity).
    {
        let installed = gate
            .installed
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        if installed.bytes.as_deref() == Some(&*bytes) {
            return InstallDisposition::AlreadyCurrent {
                epoch: installed.epoch,
            };
        }
    }
    let epoch = {
        let cur = gate
            .authorized
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if candidate.epoch() <= cur.epoch() || candidate.epoch() < gate.floor {
            let (current, cand) = (cur.epoch().max(gate.floor), candidate.epoch());
            drop(cur);
            // Steady-state sources don't spam this: the file path
            // dedups unchanged bytes, and a coordinator only sends when
            // it holds strictly newer than the client's claim — a
            // refusal here is a genuinely stale channel.
            tracing::warn!(target: "mesh", current, candidate = cand, source = %source, "snapshot_rollback_refused");
            emit_rejection(
                &gate,
                &bytes,
                source,
                format!("rollback_refused: current={current} candidate={cand}"),
            );
            return InstallDisposition::RollbackRefused {
                current,
                candidate: cand,
            };
        }
        commit_candidate(&gate, cur, candidate, &bytes, source.as_str())
    };
    // Offers only: a re-evaluate installs bytes that were kept already.
    if let Some(keep) = gate.keep {
        keep.send_replace(Some(bytes.to_vec()));
    }
    InstallDisposition::Installed { epoch }
}

/// Commit a verified candidate as the installed state: swap it in, recompute
/// the relay ceiling (authorized ∩ selected) in the same pass, record the
/// installed bytes, then log and emit `snapshot_installed` plus one
/// `peer_removed` per departure (the old ∖ new diff). The ONE tail behind both
/// of the gate's intakes (an offer and the same-epoch re-evaluate), so a step
/// added here reaches both. Takes the authorized write guard: each intake
/// decides under that same guard. Returns the epoch.
fn commit_candidate(
    gate: &InstallGate<'_>,
    mut cur: RwLockWriteGuard<'_, AuthorizedSet>,
    candidate: AuthorizedSet,
    bytes: &[u8],
    source: &'static str,
) -> u64 {
    let removed: Vec<MeshId> = cur
        .member_ids()
        .filter(|id| !candidate.contains(id))
        .copied()
        .collect();
    *cur = candidate;
    let effective = effective_relays(cur.relays(), gate.relay_selection);
    let (epoch, members) = (cur.epoch(), cur.len());
    drop(cur);
    {
        let mut installed = gate
            .installed
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        installed.bytes = Some(bytes.to_vec());
        installed.epoch = epoch;
    }
    {
        let mut ceiling = gate.ceiling.write().unwrap_or_else(PoisonError::into_inner);
        ceiling.epoch = epoch;
        ceiling.effective = effective;
    }
    tracing::info!(target: "mesh", epoch, members, source, "snapshot_installed");
    if let Some(tx) = gate.events {
        // An unbounded send fails only when the daemon-side receiver is gone
        // (shutdown); nothing to do but keep running.
        let _ = tx.send(MeshEvent::SnapshotInstalled {
            epoch,
            members,
            authority_key_sec1: gate.root_pub.to_vec(),
            source,
        });
        for peer in removed {
            let _ = tx.send(MeshEvent::PeerRemoved { peer, epoch });
        }
    }
    epoch
}

/// The embedded persona's [`CoordInstallSink`] (byzantion/5.4): routes an
/// inbound coord `Publish` into the supervisor loop
/// ([`Event::InboundPublish`] → `try_install` → `SnapshotSource::Publish` →
/// immediate sweep) so the ONE gate and its loop-owned follow-through stay
/// the only door. Constructed inside the supervisor from its own channel —
/// never injected (the ADR 0020 wiring layer).
struct LoopInstallSink {
    tx: mpsc::Sender<Event>,
}

#[async_trait::async_trait]
impl CoordInstallSink for LoopInstallSink {
    async fn publish(&self, _peer: MeshId, bytes: Vec<u8>) -> InstallDisposition {
        // The peer is deliberately unused: proxd's `serve_conn` closes a
        // non-member before any request is read, so a publisher here is
        // already a member and H3's self-inclusion clause has nothing to add.
        // The hosted router is the persona that needs it.
        let (reply, rx) = oneshot::channel();
        if self
            .tx
            .send(Event::InboundPublish { bytes, reply })
            .await
            .is_err()
        {
            return InstallDisposition::Invalid {
                reason: "supervisor stopped".into(),
            };
        }
        rx.await.unwrap_or(InstallDisposition::Invalid {
            reason: "supervisor stopped".into(),
        })
    }
}

impl SupervisorCore {
    fn thresholds(&self) -> Thresholds {
        Thresholds {
            degraded_misses: self.keepalive.degraded_misses,
            gone_misses: self.keepalive.gone_misses,
        }
    }

    #[cfg(test)]
    fn tap(&self, ev: TapEvent) {
        if let Some(tap) = &self.tap {
            let _ = tap.send(ev);
        }
    }

    /// One poll tick: maybe-install a changed snapshot, then ALWAYS sweep,
    /// then reconcile the static-peer dials and the derived coordinator
    /// clients (byzantion/5.4). `bytes` is the snapshot file's current
    /// content (`None` = absent/unreadable — keep the installed set and
    /// keep polling). `now` is the tick's one clock: the install, the
    /// re-evaluate, the lapse report, the sweep and the relay-health sample
    /// all read it.
    pub(crate) fn on_tick(&mut self, bytes: Option<Vec<u8>>, now: u64) {
        if let Some(bytes) = bytes
            && self.last_snapshot_bytes.as_deref() != Some(bytes.as_slice())
        {
            self.try_install(&bytes, SnapshotSource::File, now);
            // Remember the bytes regardless of verdict: an unchanged
            // (still-bad) file must not re-log every tick.
            self.last_snapshot_bytes = Some(bytes);
        }
        self.reevaluate(now);
        // R27: the rejection budget refills exactly once per tick, so a
        // wire-rate flood on either remote source is bounded by the poll
        // interval rather than by the attacker's send rate.
        self.rejection_throttle
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .refill();
        self.report_lapsed_members(now);
        self.sweep(now);
        self.reconcile_redials();
        self.reconcile_coordinator_clients();
        // byzantion/10.5a: sampled where the tick already runs, never as a
        // second timer. Split from the fold so the deterministic tests can
        // inject relay states without an endpoint.
        let samples = self.transport.home_relay_status();
        self.sample_relay_health(samples, now);
    }

    /// Fold a `home_relay_status` sample into the RAM-only per-relay display
    /// health (byzantion/10.5a), and fire H7's forced refresh.
    ///
    /// The fold is REPLACE-per-sampled-relay, not merge: the sample is the
    /// current truth, so a relay that reconnected must not keep yesterday's
    /// gate reason. Relays absent from the sample keep their last known state
    /// — iroh reports only relays whose URL it knows, and a momentarily empty
    /// sample is not evidence that a gate lifted.
    pub(crate) fn sample_relay_health(
        &mut self,
        samples: Vec<(RelayUrl, bool, Option<String>)>,
        now: u64,
    ) {
        // The tier half comes from the seat's own cached voucher, decoded
        // WITHOUT verification: the seat pins no issuer key, so it cannot
        // verify one and must not pretend to. Display only — admission is the
        // relay's decision, made against its own pinned set.
        //
        // Validity is part of the claim (byzantion/10 audit P21): an expired
        // cached voucher entitles nothing, and reporting its tier draws a green
        // `subscribed` badge whose own tooltip names a past date, beside the red
        // gate badge — and it survives restart, because the cache file is
        // re-read at boot. Absence is the honest report, and `0`/`""` is the
        // shape the wire already has for it. The bound is EXCLUSIVE, mesh-cert's
        // own grain: the badge must not claim validity one second longer than
        // the relay would honour it.
        let (tier, tier_expiry) = match self.decoded_voucher() {
            Some(p) if now < p.expires_at_unix => (p.tier, rfc3339_unix(p.expires_at_unix)),
            _ => (0, String::new()),
        };

        for (url, connected, last_error) in samples {
            let managed = self.is_managed_relay(&url);
            let mut health = RelayHealth {
                // Tier describes the credential this seat presents, so it is
                // meaningless on a relay the credential never rides.
                tier: if managed { tier } else { 0 },
                tier_expiry: if managed {
                    tier_expiry.clone()
                } else {
                    String::new()
                },
                ..RelayHealth::default()
            };
            if !connected && let Some(rendered) = &last_error {
                let (class, reason) = classify_deny(rendered);
                health.gate_reason = reason;
                health.gated = class == DenyClass::Entitlement;
                if health.gated && managed {
                    self.force_entitlement_refresh(&url, now);
                }
            }
            self.relay_health.insert(url, health);
        }
        // After the fold, so the trigger scans the freshly recorded gates:
        // covers the "gate observed while a fresh credential is already
        // cached" entry (the set_relay_auth call site covers the other).
        self.maybe_enqueue_rebind(now);
    }

    /// H7: an entitlement deny must not wait out the daily backoff — the paid
    /// activation, the deploy, and the issuer rotation all land as exactly
    /// this transition. Nudge the daemon's fetch task ONCE, then rate-limit so
    /// a permanently-unpaid mesh cannot hot-loop the entitlement service.
    fn force_entitlement_refresh(&mut self, url: &RelayUrl, now: u64) {
        let Some(tx) = &self.entitlement_refresh else {
            return;
        };
        if let Some(last) = self.forced_refresh_at.get(url)
            && now.saturating_sub(*last) < FORCED_REFRESH_MIN_INTERVAL_SECS
        {
            return;
        }
        self.forced_refresh_at.insert(url.clone(), now);
        // Capacity-1 + try_send: a full channel already means "a refetch is
        // pending", which is precisely the state a second nudge would ask for.
        let _ = tx.try_send(());
        tracing::info!(
            target: "mesh",
            url = %url,
            "entitlement deny on a managed relay; forcing one voucher refresh"
        );
        #[cfg(test)]
        self.tap(TapEvent::ForcedVoucherRefresh {
            url: url.to_string(),
        });
    }

    /// The cached voucher's payload, decoded WITHOUT verification for display
    /// (byzantion/10.5a). The seat pins no issuer key, so it cannot verify one
    /// and deliberately does not pretend to: an unreadable token simply
    /// reports no tier. Nothing branches on this but the badge.
    fn decoded_voucher(&self) -> Option<proxenos_mesh_cert::RelayVoucherPayload> {
        crate::endpoint::decode_voucher_payload(self.relay_auth.as_deref()?)
    }

    /// Whether `url` is a Proxenos-managed relay — SUFFIX membership alone,
    /// independent of whether a voucher is currently held.
    ///
    /// The distinction matters twice, both times for the same reason: a seat
    /// with no voucher is precisely the seat that needs one. H7's forced
    /// refresh fires for a managed relay the seat cannot yet authenticate to,
    /// and the ratchet cycle must still cycle a relay whose credential was
    /// just CLEARED.
    fn is_managed_relay(&self, url: &RelayUrl) -> bool {
        url.host_str()
            .is_some_and(|host| crate::endpoint::host_under_suffix(host, &self.managed_suffixes))
    }

    /// The credential to present to `url`, if any — `Some` iff a voucher is
    /// cached AND `url` is a managed relay. The ONE place that decision is
    /// made, so bind, reconcile, and the ratchet cycle cannot disagree.
    fn relay_auth_for(&self, url: &RelayUrl) -> Option<&str> {
        let token = self.relay_auth.as_deref()?;
        (!token.is_empty() && self.is_managed_relay(url)).then_some(token)
    }

    /// Install a freshly fetched voucher and cycle the live managed relays so
    /// it is re-presented (byzantion/10.5a, contract resolution 2).
    ///
    /// The cycle is ALWAYS Remove-then-Insert per managed URL, never a bare
    /// replacing insert. Expiry at the relay is enforced per-SLOT, not
    /// per-connection: a live iroh connection never re-presents its token, so
    /// the slot's entitlement horizon only advances when a connection is
    /// admitted afresh. This cycle IS that feed — a regression here does not
    /// surface as an error, it surfaces as a healthy paying mesh being swept
    /// at validity + slack, which is why the ordering has its own test.
    ///
    /// The 10.5a build left "does `insert_relay` alone re-dial" as an
    /// informational question; the local twin then MEASURED the sharper
    /// fact (byzantion/10.5a verification): iroh resolves a relay's
    /// `auth_token` ONCE, at `ActiveRelayActor` creation, and neither this
    /// cycle nor a relay-side disconnect ever re-reads it — a live actor
    /// keeps the credential it was born with (the agora twin's
    /// `a_live_relay_auth_swap_never_re_authenticates` and its disconnect
    /// sibling are the standing tripwires; when iroh changes this, they fail
    /// loudly). The cycle therefore feeds relay actors created LATER — and
    /// the slot horizon, via every fresh admission — while the live-actor
    /// half is [`maybe_enqueue_rebind`](Self::maybe_enqueue_rebind): when a
    /// managed relay is GATED and the stored credential differs from the one
    /// the endpoint was bound with, the whole endpoint rebinds — the one
    /// client-side lever that reaches a live actor.
    pub(crate) fn set_relay_auth(&mut self, token: Option<String>) {
        if self.relay_auth == token {
            return;
        }
        self.relay_auth = token;
        if !self.relay_transport_bound {
            // The 0→n floor again: no relay transport to cycle. The token is
            // stored and takes effect at the next restart's bind.
            return;
        }
        // Suffix membership, not credential presence: a CLEARED token must
        // still cycle the relays it used to ride, or the seat keeps transiting
        // on a connection authenticated by a voucher it no longer has.
        let managed: Vec<RelayUrl> = self
            .relay_map_belief
            .iter()
            .filter(|url| self.is_managed_relay(url))
            .cloned()
            .collect();
        for url in &managed {
            let _ = self.relay_ops.send(RelayOp::Remove(url.clone()));
            let _ = self.relay_ops.send(RelayOp::Insert {
                url: url.clone(),
                auth_token: self.relay_auth_for(url).map(str::to_string),
            });
        }
        if !managed.is_empty() {
            tracing::info!(
                target: "mesh",
                relays = managed.len(),
                credential = self.relay_auth.is_some(),
                "relay credential updated; cycling managed relays"
            );
        }
        #[cfg(test)]
        self.tap(TapEvent::RelayAuthCycled {
            urls: managed.iter().map(ToString::to_string).collect(),
        });
        self.maybe_enqueue_rebind(now_unix());
    }

    /// Enqueue a full endpoint rebind iff the freshly stored credential
    /// cannot reach the live relay actor any other way (byzantion/10.5a
    /// as-built; see [`set_relay_auth`](Self::set_relay_auth) for the
    /// measured iroh behaviour this cures).
    ///
    /// The trigger is deliberately narrow — ALL of:
    /// - the stored credential differs from the one the endpoint was bound
    ///   with (a rebind would actually change what is presented);
    /// - some managed relay IN THE LIVE RELAY MAP is currently GATED
    ///   (`entitlement:`-class deny) — the relay is refusing us and only a
    ///   re-presented credential can fix it. A healthy daily refresh never
    ///   rebinds: the relays are connected, nothing is asking for the new
    ///   token, and dropping every live connection for it would be pure
    ///   damage. The scan is over `relay_map_belief`, never over
    ///   `relay_health` (byzantion/10 audit P20): the health map is
    ///   insert-only history, so a relay de-authorized or de-selected while
    ///   gated leaves its `gated` row standing for the process lifetime and
    ///   would arm this trigger on every daily rotation, on a seat where
    ///   nothing is refusing anything. The two key spaces do join — the
    ///   `mesh_status` bootstrap block already looks health up by belief URL,
    ///   asserted live by the agora twin's `bootstrap_gate_reaches_the_wire_live`;
    /// - the [`REBIND_MIN_INTERVAL_SECS`] limiter allows it.
    ///
    /// Both entries to this state call here: a fresh credential landing while
    /// gated ([`set_relay_auth`](Self::set_relay_auth)) and a gate observed
    /// while a fresh credential is already cached (the health fold). Together
    /// they cover first activation AND the long-uptime case — an endpoint
    /// older than the voucher validity re-presents its expired birth token on
    /// the next reconnect, is denied, H7 refetches, and this rebind is what
    /// ends the loop (before it, only a daemon restart did).
    fn maybe_enqueue_rebind(&mut self, now: u64) {
        if self.relay_auth == self.relay_auth_bound {
            return;
        }
        if !self.relay_map_belief.iter().any(|url| {
            self.is_managed_relay(url) && self.relay_health.get(url).is_some_and(|h| h.gated)
        }) {
            return;
        }
        if now.saturating_sub(self.last_rebind_at) < REBIND_MIN_INTERVAL_SECS {
            return;
        }
        self.last_rebind_at = now;
        let urls: Vec<String> = self
            .relay_map_belief
            .iter()
            .map(ToString::to_string)
            .collect();
        tracing::info!(
            target: "mesh",
            relays = urls.len(),
            credential = self.relay_auth.is_some(),
            "managed relay gated and the fresh credential is unpresentable \
             on the live endpoint; rebinding"
        );
        let _ = self.relay_ops.send(RelayOp::Rebind {
            urls,
            token: self.relay_auth.clone(),
            suffixes: self.managed_suffixes.clone(),
        });
    }

    /// The ONE install gate ([`install_snapshot`]) plus the loop-owned
    /// follow-through: the `relay_hint_stripped` dedup prune, the live
    /// relay-map reconcile (byzantion/5.3), and — when serving the embedded
    /// coordinator — the `on_installed` prune/notify hook (byzantion/5.4).
    /// Returns the gate's disposition.
    /// The install gate over this core's shared state (the boot install
    /// builds its own, before the core exists).
    fn install_gate(&self) -> InstallGate<'_> {
        InstallGate {
            authorized: &self.authorized,
            installed: &self.installed,
            ceiling: &self.ceiling,
            relay_selection: self.relay_selection.as_deref(),
            root_pub: &self.root_pub,
            policy: self.policy,
            events: self.events.as_ref(),
            throttle: &self.rejection_throttle,
            reevaluate_refused: &self.reevaluate_refused,
            floor: self.snapshot_floor,
            keep: self.keep_installs.as_ref(),
        }
    }

    fn try_install(
        &mut self,
        bytes: &[u8],
        source: SnapshotSource,
        now: u64,
    ) -> InstallDisposition {
        let disposition =
            install_snapshot(self.install_gate(), Intake::Offer { bytes, source }, now);
        if let InstallDisposition::Installed { epoch } = disposition {
            self.after_install(epoch, source.as_str(), true);
        }
        disposition
    }

    /// The ceiling heal (release-readiness T8.3, operator ruling D-c; inside
    /// the gate since T8 D2(b)): the gate's same-bytes [`Intake::Reevaluate`]
    /// at `now`, then the shared follow-through at the unchanged epoch. A seat
    /// whose clock ran behind the signer's heals when it corrects instead of
    /// waiting for a newer epoch or a restart.
    fn reevaluate(&mut self, now: u64) -> InstallDisposition {
        let disposition = install_snapshot(self.install_gate(), Intake::Reevaluate, now);
        if let InstallDisposition::Installed { epoch } = disposition {
            self.after_install(epoch, REEVALUATE_SOURCE, false);
        }
        disposition
    }

    /// The loop-owned follow-through of a committed install, shared by the
    /// gate's two intakes ([`Self::try_install`], [`Self::reevaluate`]). Only
    /// a moved epoch is pushed to coord connections; a re-evaluate prunes the
    /// directory (its rebuild can remove members) but has no new epoch.
    fn after_install(
        &mut self,
        epoch: u64,
        // Read only by the test tap.
        #[cfg_attr(not(test), allow(unused_variables))] source: &'static str,
        epoch_moved: bool,
    ) {
        self.stripped_hint_warned.retain(|(_, e)| *e == epoch);
        if epoch_moved {
            self.lapse_reported = LapseReported::default();
        }
        #[cfg(test)]
        self.tap(TapEvent::SnapshotInstalled { epoch, source });
        // Same bytes carry the same relays, so a heal has nothing to
        // reconcile — and on an endpoint bound relay-less the reconcile
        // re-WARNs its posture every time it runs.
        if epoch_moved {
            self.reconcile_relay_map();
        }
        if let Some(coord) = &self.coord {
            if epoch_moved {
                coord.on_installed(epoch);
            } else {
                coord.prune_directory(epoch);
            }
        }
        // Post-prune, so the fresh entry lands in the new epoch's directory
        // (and the relay_url tracks the reconciled ceiling); after a heal,
        // this seat's own cert may be the one healed.
        self.seed_own_directory_entry();
    }

    /// Seed/refresh this seat's own entry in the SERVING directory
    /// (byzantion/5.4 — about-self trivially true; advisory reachability
    /// like every directory row). No-op unless serving; refused (and
    /// debug-logged) while this seat is outside its own installed set, or when
    /// the entry is over the directory's size limits — the same door every
    /// publisher passes.
    fn seed_own_directory_entry(&self) {
        let Some(coord) = &self.coord else {
            return;
        };
        let entry = crate::coord::NodeAddr {
            endpoint_id: self.local_id.to_vec(),
            services: self.services.clone(),
            relay_url: self
                .ceiling
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .self_relay_url(),
            published_at_unix: now_unix(),
        };
        if let Err(reason) = coord.directory_publish(self.local_id, entry) {
            tracing::debug!(target: "agora", reason = %reason, "own directory seed skipped");
        }
    }

    /// Diff the endpoint's live relay map (as this seat's own ops have
    /// driven it) against the installed effective ceiling and enqueue the
    /// insert/remove ops (byzantion/5.3). The 0↔n asymmetry, stated: n→0
    /// still REMOVES every relay live (enforcement lands; the residual relay
    /// TRANSPORT is the WARN-logged rebind remnant), while 0→n stages
    /// entirely — an endpoint bound `RelayMode::Disabled` has no relay
    /// transport to insert into (the recorded floor; WARN names it).
    fn reconcile_relay_map(&mut self) {
        let new: Vec<RelayUrl> = {
            let c = self.ceiling.read().unwrap_or_else(PoisonError::into_inner);
            if !c.active() {
                return;
            }
            c.effective.iter().map(|r| r.url.clone()).collect()
        };
        let removed: Vec<RelayUrl> = self
            .relay_map_belief
            .iter()
            .filter(|u| !new.contains(u))
            .cloned()
            .collect();
        let added: Vec<RelayUrl> = new
            .iter()
            .filter(|u| !self.relay_map_belief.contains(u))
            .cloned()
            .collect();
        if removed.is_empty() && added.is_empty() {
            return;
        }
        if !self.relay_transport_bound {
            // The 0→n floor: nothing to insert into; the ceiling change
            // takes effect at the next restart's bind.
            tracing::warn!(
                target: "mesh",
                staged = added.len(),
                "relays authorized but this endpoint is bound relay-less \
                 (the bootstrap/LAN-only posture); relay homing begins at \
                 the next restart"
            );
            return;
        }
        for url in &removed {
            tracing::warn!(target: "mesh", url = %url, "relay_dropped");
            let _ = self.relay_ops.send(RelayOp::Remove(url.clone()));
        }
        for url in &added {
            let _ = self.relay_ops.send(RelayOp::Insert {
                url: url.clone(),
                // A relay entering the ceiling gets the credential straight
                // away (byzantion/10.5a) — waiting for the next refresh would
                // burn a deny on every ceremony that adds a managed relay.
                auth_token: self.relay_auth_for(url).map(str::to_string),
            });
        }
        if new.is_empty() {
            tracing::warn!(
                target: "mesh",
                "relay ceiling emptied; the relay transport itself remains \
                 until restart (the rebind floor)"
            );
        }
        self.relay_map_belief = new;
        // A relay leaving the live map takes its RAM-only health and its
        // forced-refresh stamp with it (byzantion/10 audit P20). Hygiene
        // rather than the fix — the rebind trigger no longer reads
        // `relay_health` as posture — but it keeps both insert-only maps
        // bounded by the relays this seat is actually homed on across a
        // long-lived process. Deliberately below the three early returns
        // above: on each of those the belief did not move either, and
        // pruning at epoch 0 would blank the bootstrap rows the subscribe
        // banner is drawn from.
        let belief = &self.relay_map_belief;
        self.relay_health.retain(|url, _| belief.contains(url));
        self.forced_refresh_at.retain(|url, _| belief.contains(url));
        #[cfg(test)]
        self.tap(TapEvent::RelayReconciled {
            added: added.iter().map(ToString::to_string).collect(),
            removed: removed.iter().map(ToString::to_string).collect(),
        });
    }

    /// The ceiling chokepoint (byzantion/5.3): every composed relay hint —
    /// static, derived, stoa/inference resolution — passes through here
    /// before it can reach a dial. Inactive ceiling (the epoch-0 bootstrap
    /// window) passes everything; active, an out-of-ceiling hint is
    /// STRIPPED — the dial proceeds on its remaining paths, never refused
    /// (no DoS lever) — with `relay_hint_stripped` once per (peer, epoch).
    fn filter_relay_hint(&mut self, peer: MeshId, hint: Option<String>) -> Option<String> {
        let hint = hint?;
        let epoch = {
            let c = self.ceiling.read().unwrap_or_else(PoisonError::into_inner);
            if c.permits(&hint) {
                return Some(hint);
            }
            c.epoch
        };
        if self.stripped_hint_warned.insert((peer, epoch)) {
            tracing::warn!(target: "mesh", peer = %hex(&peer), url = %hint, "relay_hint_stripped");
            #[cfg(test)]
            self.tap(TapEvent::RelayHintStripped { peer, url: hint });
        }
        None
    }

    /// The loud half of `future/0120`: a lapse ends a member's connections
    /// within a tick, so it is reported where an operator looks, once per
    /// lapse in an installed epoch. Log only (no audit kind, no wire field).
    fn report_lapsed_members(&mut self, now: u64) {
        let (lapsed, every_other_lapsed, own_lapsed) = {
            let set = self
                .authorized
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            lapsed_members(&set, self.local_id, now)
        };
        // Forget whatever is back in window (a clock stepped backwards
        // re-admits, `AuthorizedSet::contains_at`), so a second lapse in the
        // same epoch is reported like the first.
        let lapsed_now: HashSet<MeshId> = lapsed.iter().map(|(id, _, _)| *id).collect();
        self.lapse_reported
            .members
            .retain(|id| lapsed_now.contains(id));
        self.lapse_reported.every_other &= every_other_lapsed;
        self.lapse_reported.own &= own_lapsed;
        for (id, device_uuid, not_after_unix) in lapsed {
            if !self.lapse_reported.members.insert(id) {
                continue;
            }
            // The uuid and expiry are each logged only when known (an Option
            // field records nothing for None).
            if id == self.local_id {
                // Its peers refuse this seat, and its own sweep's grant and
                // agent clauses end the served connections they judge as
                // `revoked`.
                // OWN_CERT_LAPSED below names the remedy.
                tracing::warn!(
                    target: "mesh",
                    peer = %hex(&id),
                    device_uuid = device_uuid.as_deref(),
                    not_after_unix,
                    "this seat's own member cert expired; every peer refuses it"
                );
            } else {
                tracing::warn!(
                    target: "mesh",
                    peer = %hex(&id),
                    device_uuid = device_uuid.as_deref(),
                    not_after_unix,
                    "member cert expired; its mesh connections are closed and refused"
                );
            }
        }
        if every_other_lapsed && !self.lapse_reported.every_other {
            self.lapse_reported.every_other = true;
            tracing::error!(target: "mesh", "{EVERY_OTHER_MEMBER_LAPSED}");
        }
        if own_lapsed && !self.lapse_reported.own {
            self.lapse_reported.own = true;
            tracing::error!(target: "mesh", "{OWN_CERT_LAPSED}");
        }
    }

    /// Close every registered connection that the installed set does not let
    /// stay ([`connection_close`]: its peer's membership and key, and this
    /// seat's own key for one it dialed), then every survivor whose SELECTED
    /// path transits a relay outside the effective ceiling (byzantion/5.3). Runs
    /// EVERY tick (see the module docs); idempotent, and cheap with none to close.
    ///
    /// The first two clauses are deliberately KIND-AGNOSTIC — they sweep the
    /// whole registry. The THIRD is not (gortyn/1.1): a grant-coverage clause
    /// applies `ssh-admission` policy, and presence, stoa, coord and inference
    /// are not grant-covered in the general case, so an unscoped one would
    /// close nearly every connection on the mesh.
    ///
    /// **The `ConnKind::Ssh` conjunct below is belt-and-braces, not the
    /// control.** The clause only fires on a non-empty `admitted_services`,
    /// and that list is written in exactly one place — `Event::SshAdmitted`'s
    /// arm — which refuses a non-`Ssh` entry. Splicing this conjunct out alone
    /// survives the discriminating test; splicing that guard out kills it. Do
    /// not remove either, and do not mistake which one is load-bearing.
    ///
    /// **The `Direction::TheyDialed` conjunct (gortyn/2.1 P2-1) IS directly
    /// discriminable**, unlike the kind conjunct: its test injects the state
    /// the record-site guard forbids (a `WeDialed` ssh entry with a recorded
    /// admission) and asserts the grant clause spares it —
    /// `the_grant_sweep_is_target_side_by_direction_and_spares_the_dialers_own_conn`.
    ///
    /// Retention asks `covered_against`; admission asks `verify_against`. See
    /// the `ssh` module docs.
    ///
    /// Clause order is load-bearing: membership runs FIRST, so by the time the
    /// grant clause runs it only ever sees peers that are still members, and
    /// its kills are coverage loss (`grant-revoked`) unless this seat is itself
    /// not a member at `now`, a membership loss on this side (`revoked`).
    ///
    /// `now` is the caller's instant: the tick's one clock on a tick, the
    /// instant a waking snapshot install read (a coordinator's or a
    /// publish), or a fresh read when a grant-set install wakes it or an ssh
    /// admission is recorded. Every clause, both retention handlers and every
    /// close label judge at it; nothing in the sweep reads a clock of its
    /// own.
    fn sweep(&mut self, now: u64) {
        // The membership clause judges each peer at `now`: a member whose
        // cert lapsed since the install has left the set (future/0120),
        // closed `revoked` like a removal (expiry is membership, ruling 3).
        let kill: Vec<(ConnKey, Input)> = {
            let set = self
                .authorized
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            self.registry
                .iter()
                .flat_map(|(peer, conns)| conns.iter().map(move |c| (peer, c)))
                .filter_map(|(peer, c)| {
                    let why = connection_close(&set, &self.local_id, peer, c.direction, now)?;
                    Some((
                        ConnKey {
                            peer: *peer,
                            id: c.id,
                        },
                        why,
                    ))
                })
                .collect()
        };
        for (key, why) in kill {
            self.terminate(key, why, None);
        }
        // The ceiling clause: live-path attribution off `MeshConn::path()`.
        // The predicate keys on the SELECTED path — when one exists, the
        // reported kind/relay_url are the selected path's, and a merely-
        // present-but-unselected relay path reports Direct (never kills);
        // with NO selected path, Relay/Mixed name what exists and the clause
        // fails closed toward terminate. Unknown (unmeasured/local) never
        // kills.
        let relay_kill: Vec<ConnKey> = {
            let ceiling = self.ceiling.read().unwrap_or_else(PoisonError::into_inner);
            if !ceiling.active() {
                Vec::new()
            } else {
                self.registry
                    .iter()
                    .flat_map(|(peer, conns)| {
                        conns
                            .iter()
                            .filter(|c| relay_deauthorized(c, &ceiling))
                            .map(|c| ConnKey {
                                peer: *peer,
                                id: c.id,
                            })
                    })
                    .collect()
            }
        };
        for key in relay_kill {
            self.terminate(key, Input::RelayDeauthorized, None);
        }
        // The grant-coverage clause (gortyn/1.1), SCOPED to `ConnKind::Ssh`
        // AND, since gortyn/2.1 P2-1, to `Direction::TheyDialed` — the clause
        // is TARGET-SIDE BY STATEMENT. The `ssh-admission` grant it re-checks
        // names the SERVING seat as its subject and is evaluated by the
        // serving seat's own plane; a dialer's outbound entry judged here
        // would be judged by the WRONG plane (the dialer seat is not the
        // grant's subject), and a seat that both serves and dials would tear
        // down its own healthy outbound connection. Before the dialer
        // existed this was true only vacuously (an outbound entry's
        // `admitted_services` is empty, and `any()` over an empty set is
        // false); the conjunct makes the invariant stated rather than
        // emergent. The dialer still observes revocation ≤ the gate: the
        // TARGET's sweep closes the connection (`grant-revoked`, or `revoked`
        // when the target is itself not a member) and the dialer's side sees
        // the close. Membership and ceiling clauses stay kind- and
        // direction-agnostic and cover the outbound entry.
        //
        // A connection with ZERO recorded admissions survives: nothing has
        // been consumed on it, and any new stream re-admits from scratch
        // through `verify_against`. `any` rather than `all`: a connection
        // multiplexing two admitted services loses the whole connection when
        // either loses coverage, because there is no per-stream teardown
        // primitive here and keeping the connection up would keep the
        // uncovered stream up with it.
        let (grant_kill, own): (Vec<ConnKey>, bool) = match &self.ssh_handler {
            // No handler means no ALPN means no SERVING `ConnKind::Ssh` entry
            // can exist (an outbound dial-leg entry can — and is exactly what
            // the direction conjunct excludes), so on a dialer-only seat this
            // arm is the honest empty rather than a judgment.
            None => (Vec::new(), false),
            Some(h) => {
                let set = self
                    .authorized
                    .read()
                    .unwrap_or_else(PoisonError::into_inner);
                // This seat's own membership, judged at `now` from the guard
                // handed to the handler, so the label and the handler's answer
                // rest on one set by construction. (Every snapshot install
                // runs on this task and the sweep is synchronous, so every
                // clause of one sweep reads the same set.) A seat that is not
                // a member (its cert lapsed, or the set no longer binds it)
                // retains nothing, and that is a membership loss: the closes
                // it makes read `revoked`, never `grant-revoked`, which is
                // omission's (threat-model rulings 2 and 3;
                // rr-k1-lapse-handling-1). Only the label depends on it; what
                // closes is the handler's answer, at the same `now`, so the
                // answer and the label cannot straddle the expiry second.
                let own = !set.contains_at(&self.local_id, now);
                let kill = self
                    .registry
                    .iter()
                    .flat_map(|(peer, conns)| {
                        conns
                            .iter()
                            .filter(|c| {
                                c.kind == ConnKind::Ssh
                                    && c.direction == Direction::TheyDialed
                                    && c.admitted_services
                                        .iter()
                                        .any(|s| !h.retains(*peer, &set, s, now))
                            })
                            .map(|c| ConnKey {
                                peer: *peer,
                                id: c.id,
                            })
                    })
                    .collect();
                (kill, own)
            }
        };
        // At posture `audit` the ssh handler retains everything, so nothing
        // closes here, whatever `own` says.
        let input = if own {
            Input::Revoked
        } else {
            Input::GrantRevoked
        };
        for key in grant_kill {
            self.terminate(key, input.clone(), None);
        }
        // The agent key-coverage clause (gortyn/4.1), SCOPED to
        // `ConnKind::SshAgent` AND `Direction::TheyDialed` — target-side by
        // statement, for the ssh clause's reasons verbatim: the
        // `ssh-signing` records it re-checks name the KEY-HOLDING seat as
        // their subject and are evaluated by that seat's own plane, so a
        // dialer's outbound entry judged here would be judged by the WRONG
        // plane, and a seat that both serves and dials would tear down its
        // own healthy outbound connection.
        //
        // **The load-bearing control is the record-site guard, not this
        // conjunct** (the gortyn/1.1 landmine, restated): the clause only
        // fires on a connection with a non-empty `served_keys`, so what
        // actually keeps agent retention policy off every other kind is that
        // their lists stay EMPTY — enforced at `Event::SshAgentKeyServed`'s arm,
        // the one place the list can be written. Splicing this conjunct out
        // alone SURVIVES the discriminating test; splicing that guard out
        // kills it. Both are kept; do not mistake which one is checkable.
        //
        // A connection with ZERO records survives: nothing has been served on
        // it, and a new request re-verifies from scratch. `any` rather than
        // `all`: there is no per-stream teardown primitive here, so a
        // connection that served two keys loses the whole connection when
        // either loses coverage — keeping it up would keep the uncovered
        // key's stream up with it.
        //
        // `retains_key` asks `covered_signing_keys`, never `verify`: the
        // ledger and staleness are skipped by design, so the sweep never
        // spends and a count-of-1 record's connection survives exhaustion.
        // An unresolvable peer retains nothing. A peer outside the set has
        // already been closed by the membership clause above, which is why
        // clause order is load-bearing here too. A peer whose cert has
        // lapsed is closed there as well, since that clause judges at `now`
        // (`future/0120`), and the handler judges at the same `now`. Every
        // snapshot install runs on this task and the sweep is synchronous, so
        // both clauses read the same set: on a set that binds the peer once,
        // `agent_coverage_close`'s `lapsed` term cannot be reached from
        // either caller (this sweep or the record-time re-check). It stays
        // so that the label does not rest on clause order: a lapsed peer's
        // close is attributed `revoked`, not `grant-revoked`, because expiry
        // is membership loss (threat-model ruling 3), and `grant-revoked` is
        // reserved for grant omission (ruling 2). This seat's OWN loss of
        // membership (its seat proof fails, so the handler retains nothing
        // for any peer) is attributed `revoked` for the same reason, as the
        // grant clause does, judged from the guard handed to the handler.
        // The expiry test is here rather than inside `retains_key`, so that
        // seam keeps its one question (is this key still covered?).
        let agent_kill: Vec<(ConnKey, Input)> = match &self.ssh_agent_handler {
            // No handler means no ALPN means no SERVING `ConnKind::SshAgent`
            // entry can exist (an outbound dial-leg entry can — and is
            // exactly what the direction conjunct excludes), so on a
            // dialer-only seat this arm is the honest empty rather than a
            // judgment.
            None => Vec::new(),
            Some(h) => {
                let set = self
                    .authorized
                    .read()
                    .unwrap_or_else(PoisonError::into_inner);
                let local = self.local_id;
                self.registry
                    .iter()
                    .flat_map(|(peer, conns)| {
                        conns.iter().filter_map(|c| {
                            agent_coverage_close(h, *peer, c, &set, now, local).map(|input| {
                                (
                                    ConnKey {
                                        peer: *peer,
                                        id: c.id,
                                    },
                                    input,
                                )
                            })
                        })
                    })
                    .collect()
            }
        };
        for (key, input) in agent_kill {
            self.terminate(key, input, None);
        }
        self.prune_agent_slots();
    }

    /// Every coordinator's directory slice, unioned by peer. Sources are
    /// visited in `MeshId` order and the FIRST slice carrying a peer wins, so
    /// the result is deterministic and one coordinator cannot silently
    /// restate another's row for the same peer.
    fn directory_union(&self) -> BTreeMap<MeshId, &DirEntry> {
        let mut out: BTreeMap<MeshId, &DirEntry> = BTreeMap::new();
        for slice in self.directory.values() {
            for (peer, entry) in slice {
                out.entry(*peer).or_insert(entry);
            }
        }
        out
    }

    /// One peer's advisory directory row, under the same first-source-wins
    /// rule as [`SupervisorCore::directory_union`].
    fn directory_entry(&self, peer: &MeshId) -> Option<&DirEntry> {
        self.directory
            .values()
            .find_map(|slice| slice.get(peer).map(|e| (peer, e)))
            .map(|(_, e)| e)
    }

    /// The current dial-target list: the static list (the manual override —
    /// operator hints/relay beat directory data for the same peer), then
    /// derived targets from `AuthorizedSet` ∩ directory entries advertising
    /// `presence` (byzantion/2.1; full-mesh this phase — the recorded
    /// trigger for smarter topology is fleet-scale pain / phase-4 routing).
    /// Never self, never a non-member. Every composed relay hint — static AND
    /// derived — passes the ceiling chokepoint before it can reach a dial
    /// (byzantion/5.3).
    ///
    /// **Membership gates a DERIVED candidate here, before the chokepoint
    /// (M8/R28).** It used to gate only downstream, in `reconcile_redials`,
    /// so every row of the coordinator-supplied `directory` — a remote map
    /// replaced wholesale, with no membership filter and no size cap —
    /// reached `filter_relay_hint` first and could insert into the
    /// `stripped_hint_warned` dedup set. That set's only prune fires inside
    /// `try_install`'s `Installed` arm, so in steady state (no epoch advance)
    /// it never runs: a coordinator rotating fabricated 32-byte endpoint ids
    /// with an out-of-ceiling `relay_url` added a fresh entry — and a fresh
    /// unbounded WARN line — on every poll tick, forever. Filtering here
    /// bounds the dedup set by membership exactly like `mint_for_peer`'s
    /// call site already is. `reconcile_redials` keeps its own check: it is
    /// the pre-dial re-read, and a peer can be revoked between the two.
    ///
    /// STATIC peers are deliberately NOT filtered here — they are
    /// operator-configured and bounded by the config file, and dropping them
    /// from the target list would hide an operator's own typo behind silence
    /// rather than behind `reconcile_redials`'s refusal.
    fn dial_targets(&mut self) -> Vec<StaticPeer> {
        let mut targets = self.static_peers.clone();
        let mut seen: HashSet<MeshId> = targets.iter().map(|p| p.id).collect();
        // Before the set's lock below: the listing takes that lock itself.
        let served = self.serving_directory_view();
        let now = now_unix();
        {
            let set = self
                .authorized
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            for (id, entry) in self.directory_union() {
                if id == self.local_id
                    || seen.contains(&id)
                    || !entry.presence
                    || !set.contains_at(&id, now)
                {
                    continue;
                }
                seen.insert(id);
                targets.push(StaticPeer {
                    id,
                    relay_url: entry.relay_url.clone(),
                    hints: vec![],
                });
            }
            // A coordinator-serving seat derives dials from its OWN serving
            // directory too (byzantion/5.4): members that publish TO it are
            // dial targets even when it polls no upstream. Client-directory
            // and static entries win the same-peer conflict (already `seen`).
            for (id, presence, relay_url) in served {
                if id == self.local_id
                    || seen.contains(&id)
                    || !presence
                    || !set.contains_at(&id, now)
                {
                    continue;
                }
                seen.insert(id);
                targets.push(StaticPeer {
                    id,
                    relay_url,
                    hints: vec![],
                });
            }
        }
        for target in &mut targets {
            target.relay_url = self.filter_relay_hint(target.id, target.relay_url.take());
        }
        targets
    }

    /// The serving directory projected to derived-dialing shape
    /// (byzantion/5.4): `(id, advertises-presence, relay_url)` per entry.
    /// Empty when not serving. Advisory like the client directory —
    /// membership still gates at dial AND admission.
    fn serving_directory_view(&self) -> Vec<(MeshId, bool, Option<String>)> {
        let Some(coord) = &self.coord else {
            return Vec::new();
        };
        coord
            .directory_list()
            .into_iter()
            .filter_map(|e| {
                let id: MeshId = e.endpoint_id.as_slice().try_into().ok()?;
                Some((
                    id,
                    e.services.iter().any(|s| s == crate::PRESENCE_SERVICE),
                    e.relay_url,
                ))
            })
            .collect()
    }

    /// Reconcile the derived coordinator clients (byzantion/5.4): fetch
    /// targets = membership ∩ directory entries advertising `coord` (the
    /// client directory ∪ the serving directory), never self, never a
    /// static `[[mesh.coordinators]]` id (a static entry always wins its
    /// derived twin — the manual override). One `coordinator::client` per
    /// target, spawned under a child of run()'s token and cancelled when
    /// the target stops qualifying (left the set or stopped advertising).
    /// The semantic bar: a seat that reaches ANY one coordinator learns the
    /// others with zero config.
    fn reconcile_coordinator_clients(&mut self) {
        self.prune_static_coordinators();
        let Some(shutdown) = self.coord_shutdown.clone() else {
            return; // the loop is not running (deterministic-test posture)
        };
        let mut desired: HashMap<MeshId, Option<String>> = HashMap::new();
        // Before the set's lock below: the listing takes that lock itself.
        let served = self
            .coord
            .as_ref()
            .map(|coord| coord.directory_list())
            .unwrap_or_default();
        let now = now_unix();
        {
            let set = self
                .authorized
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            for (id, entry) in self.directory_union() {
                if entry.coord && id != self.local_id && set.contains_at(&id, now) {
                    desired.insert(id, entry.relay_url.clone());
                }
            }
            for e in served {
                let Ok(id) = MeshId::try_from(e.endpoint_id.as_slice()) else {
                    continue;
                };
                if id != self.local_id
                    && set.contains_at(&id, now)
                    && e.services.iter().any(|s| s == crate::COORD_SERVICE)
                {
                    desired.entry(id).or_insert(e.relay_url);
                }
            }
        }
        desired.retain(|id, _| !self.static_coordinator_ids.contains(id));

        // Cancel clients whose target no longer qualifies…
        let sessions = &mut self.coordinator_sessions;
        let directory = &mut self.directory;
        self.coord_clients.retain(|id, token| {
            if desired.contains_key(id) {
                true
            } else {
                tracing::info!(target: "mesh", coordinator = %hex(id), "derived coordinator dropped");
                token.cancel();
                // A cancelled task may exit without its disconnect edge —
                // prune the advisory session entry with the client. Its
                // directory slice goes too (M8/R29): nothing will refresh it,
                // and a dropped coordinator's stale rows must not keep
                // deriving dials.
                sessions.remove(id);
                directory.remove(id);
                false
            }
        });
        // …and spawn one per newly-qualified target.
        for (id, relay_url) in desired {
            if self.coord_clients.contains_key(&id) {
                continue;
            }
            tracing::info!(target: "mesh", coordinator = %hex(&id), "derived coordinator learned");
            let token = shutdown.child_token();
            self.coord_clients.insert(id, token.clone());
            self.tasks.spawn(crate::coordinator::client(
                self.transport.clone(),
                CoordinatorPeer {
                    id,
                    relay_url,
                    hints: vec![],
                },
                self.root_pub.clone(),
                crate::coord::NodeAddr {
                    endpoint_id: self.local_id.to_vec(),
                    services: self.services.clone(),
                    // Stamped per publish from the live ceiling, like
                    // published_at_unix (the static-client discipline).
                    relay_url: None,
                    published_at_unix: 0,
                },
                self.installed.clone(),
                self.authorized.clone(),
                self.ceiling.clone(),
                self.poll_interval,
                self.tx.clone(),
                token,
            ));
        }
    }

    /// Whether a coordinator's word is still taken: a current member at
    /// this instant, or anyone before the first install (epoch 0).
    fn coordinator_admitted(&self, id: &MeshId) -> bool {
        crate::coordinator::admitted(&self.installed, &self.authorized, id)
    }

    /// A static `[[mesh.coordinators]]` client is config and is never
    /// cancelled: when its coordinator stops being a member it parks itself
    /// (t13/92). Its advisory session entry and its directory slice go here,
    /// as a dropped derived client's do (M8/R29): nothing a non-member says
    /// keeps deriving dials. Epoch 0 prunes nothing (no set to judge by).
    fn prune_static_coordinators(&mut self) {
        let gone: Vec<MeshId> = self
            .static_coordinator_ids
            .iter()
            .filter(|id| !self.coordinator_admitted(id))
            .copied()
            .collect();
        for id in gone {
            self.coordinator_sessions.remove(&id);
            self.directory.remove(&id);
        }
    }

    /// Schedule a dial for every target (static + derived) that is
    /// authorized, has no live connection, and has no dial in flight.
    /// Revoked/absent peers are never dialed (checked here AND re-checked
    /// pre-dial inside the task); inbound-only peers are not in this list
    /// and are never redialed.
    fn reconcile_redials(&mut self) {
        let targets = self.dial_targets();
        for target in targets {
            let peer = target.id;
            // A live PRESENCE connection suppresses the redial; a stoa-only
            // entry must not (byzantion/3.2 — a request-scoped stoa conn is
            // not presence coverage).
            if self
                .registry
                .get(&peer)
                .is_some_and(|v| v.iter().any(|c| c.kind == ConnKind::Presence))
            {
                continue;
            }
            let authorized = self
                .authorized
                .read()
                .map(|s| s.contains_at(&peer, now_unix()))
                .unwrap_or(false);
            if !authorized {
                continue;
            }
            let state = self.redial.entry(peer).or_default();
            if state.inflight {
                continue;
            }
            state.inflight = true;
            let delay = backoff_delay(state.attempt);
            let transport = self.transport.clone();
            let authorized = self.authorized.clone();
            let tx = self.tx.clone();
            self.tasks.spawn(async move {
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                // Pre-dial re-check: the peer may have been revoked while we
                // backed off.
                let still_member = authorized
                    .read()
                    .map(|s| s.contains_at(&target.id, now_unix()))
                    .unwrap_or(false);
                if !still_member {
                    let _ = tx
                        .send(Event::DialFailed {
                            peer: target.id,
                            attempted: false,
                        })
                        .await;
                    return;
                }
                let dial = async {
                    match &target.relay_url {
                        Some(url) => {
                            transport
                                .dial_with_relay(target.id, url, &target.hints, PRESENCE_ALPN)
                                .await
                        }
                        None => transport.dial(target.id, &target.hints, PRESENCE_ALPN).await,
                    }
                };
                // Bound the attempt: a wedged dial must not park the redial
                // machinery forever (inflight stays true until we report).
                let res = match tokio::time::timeout(DIAL_BOUND, dial).await {
                    Ok(r) => r,
                    Err(_) => Err(MeshError::Dial("dial timed out".into())),
                };
                match res {
                    Ok(conn) => {
                        let _ = tx
                            .send(Event::Dialed {
                                peer: target.id,
                                conn,
                            })
                            .await;
                    }
                    Err(e) => {
                        tracing::debug!(target: "mesh", peer = %hex(&target.id), error = %e, "mesh dial failed");
                        let _ = tx
                            .send(Event::DialFailed {
                                peer: target.id,
                                attempted: true,
                            })
                            .await;
                    }
                }
            });
        }
    }

    /// THE one registration point — `Event::Accepted` and `Event::Dialed`
    /// both funnel here, so both directions are supervised identically.
    ///
    /// Real ALPN routing since byzantion/3.2 (the deliberate, ratified growth
    /// the M1.3 `debug_assert` reserved this site for): presence connections
    /// get the full keepalive/presence machinery; stoa connections get a
    /// closure watcher + the serving loop and NOTHING presence-shaped — they
    /// share the registry so the epoch sweep tears them down like any other,
    /// but never feed presence derivation. Any other ALPN is closed unread
    /// (fail closed; the endpoint binds only known ALPNs, so reaching that
    /// arm is a transport invariant violation, logged loudly).
    ///
    /// The order is insert, check, start (coordinator-roles part 1): the entry
    /// is in the registry before the current set is read, and no task of the
    /// connection starts before that read says its peer is a member with a
    /// capability key and, if this seat dialed, that this seat is not itself a
    /// member without one ([`connection_close`]). Returns the usable connection
    /// only then; every outbound leg's acknowledgment is this answer. The
    /// compiler holds the last step, in both directions: until
    /// [`approve`](Self::approve) there is only a [`Candidate`], which no
    /// serving task can take and no leg can send on.
    fn register(&mut self, conn: Arc<Candidate>) -> Option<Arc<dyn MeshConn>> {
        let direction = match conn.side() {
            ConnSide::Incoming => Direction::TheyDialed,
            ConnSide::Outgoing => Direction::WeDialed,
        };
        let alpn = conn.alpn();
        let kind = if alpn == PRESENCE_ALPN {
            ConnKind::Presence
        } else if alpn == STOA_ALPN {
            ConnKind::Stoa
        } else if alpn == INFERENCE_ALPN {
            ConnKind::Inference
        } else if alpn == COORD_ALPN {
            ConnKind::Coord
        } else if alpn == SSH_ALPN {
            ConnKind::Ssh
        } else if alpn == SSH_AGENT_ALPN {
            ConnKind::SshAgent
        } else {
            tracing::warn!(
                target: "mesh",
                peer = %hex(&conn.peer_id()),
                alpn = %String::from_utf8_lossy(&alpn),
                "unexpected ALPN; closing unread"
            );
            conn.close(CLOSE_PROTOCOL_ERROR, b"unexpected-alpn");
            return None;
        };
        // Fail closed: a served stoa/inference/coord connection can only
        // exist when the ALPN was offered, which start() gates on a configured
        // handler (or the serve_coordinator state) — but a missing one here
        // must still refuse, never panic or hang. An OUTBOUND stoa or
        // inference connection needs no handler (the dial leg owns its one
        // stream; nothing is served on it).
        enum Serving {
            Nothing,
            Stoa(Served<dyn StoaHandler>),
            Inference(Served<dyn InferenceHandler>),
            Coord(Arc<CoordServerState>),
            Ssh(Served<dyn crate::ssh::SshHandler>),
            SshAgent(Served<dyn crate::ssh_agent::SshAgentHandler>),
        }
        let serving = match kind {
            ConnKind::Presence => Serving::Nothing,
            ConnKind::Stoa => match direction {
                Direction::WeDialed => Serving::Nothing,
                Direction::TheyDialed => match &self.stoa_handler {
                    Some(h) => Serving::Stoa(h.clone()),
                    None => {
                        tracing::warn!(
                            target: "mesh",
                            peer = %hex(&conn.peer_id()),
                            "stoa connection without a configured handler; closing"
                        );
                        conn.close(CLOSE_PROTOCOL_ERROR, b"stoa-not-served");
                        return None;
                    }
                },
            },
            ConnKind::Inference => match direction {
                Direction::WeDialed => Serving::Nothing,
                Direction::TheyDialed => match &self.inference_handler {
                    Some(h) => Serving::Inference(h.clone()),
                    None => {
                        tracing::warn!(
                            target: "mesh",
                            peer = %hex(&conn.peer_id()),
                            "inference connection without a configured handler; closing"
                        );
                        conn.close(CLOSE_PROTOCOL_ERROR, b"inference-not-served");
                        return None;
                    }
                },
            },
            ConnKind::Coord => match &self.coord {
                Some(state) => Serving::Coord(state.clone()),
                None => {
                    tracing::warn!(
                        target: "mesh",
                        peer = %hex(&conn.peer_id()),
                        "coord connection without serve_coordinator; closing"
                    );
                    conn.close(CLOSE_PROTOCOL_ERROR, b"coord-not-served");
                    return None;
                }
            },
            // gortyn/1.1 (serving) + gortyn/2.1 P2-1 (dialing). The serving
            // leg is fail-closed exactly like stoa/coord: `None` is
            // unreachable through the transport — `start()` only offers the
            // ALPN when a handler is configured — but a missing one must
            // still refuse rather than panic or hang. The OUTBOUND leg is
            // inference's `Direction::WeDialed` exemption, which ssh now has
            // a twin of: the dial leg's pump owns its streams, nothing is
            // served on the connection, and a dialer-only seat (`serve_ssh`
            // off) has no handler to consult — so `WeDialed` registers
            // `Serving::Nothing` unconditionally. Its `admitted_services`
            // stays empty (the `Event::SshAdmitted` record-site guard refuses
            // non-serving entries), and the sweep's grant clause is
            // target-side by its stated direction conjunct, so the dialer's
            // own connection is never judged by the dialer's plane.
            ConnKind::Ssh => match direction {
                Direction::WeDialed => Serving::Nothing,
                Direction::TheyDialed => match &self.ssh_handler {
                    Some(h) => Serving::Ssh(h.clone()),
                    None => {
                        tracing::warn!(
                            target: "mesh",
                            peer = %hex(&conn.peer_id()),
                            "ssh connection without a configured handler; closing"
                        );
                        conn.close(CLOSE_PROTOCOL_ERROR, b"ssh-not-served");
                        return None;
                    }
                },
            },
            // gortyn/4.1. The serving leg is fail-closed exactly like
            // stoa/coord/ssh: `None` is unreachable through the transport —
            // `start()` only offers the ALPN when a handler is configured —
            // but a missing one must still refuse rather than panic or hang.
            // The OUTBOUND leg is the inference/ssh `Direction::WeDialed`
            // exemption's third twin: the dial leg's caller owns its stream,
            // nothing is served on the connection, and a dialer-only seat has
            // no handler to consult, so `WeDialed` registers
            // `Serving::Nothing` unconditionally. Its `served_keys` stays
            // empty (the `Event::SshAgentKeyServed` record-site guard refuses
            // non-serving entries), and the sweep's agent clause is
            // target-side by its stated direction conjunct.
            ConnKind::SshAgent => match direction {
                Direction::WeDialed => Serving::Nothing,
                Direction::TheyDialed => match &self.ssh_agent_handler {
                    Some(h) => Serving::SshAgent(h.clone()),
                    None => {
                        tracing::warn!(
                            target: "mesh",
                            peer = %hex(&conn.peer_id()),
                            "agent connection without a configured handler; closing"
                        );
                        conn.close(CLOSE_PROTOCOL_ERROR, b"agent-not-served");
                        return None;
                    }
                },
            },
        };

        // The per-peer CONNECTION bound (gortyn/4.1, P4-7). Enforced HERE,
        // at the one registration point, because a serve loop sees only its
        // own connection and there is no stream yet to carry a typed refusal
        // — so this is a REGISTRATION refusal, like membership, not a stream
        // refusal: the excess connection is closed and never registered, and
        // the peer's existing connections and their streams are untouched.
        //
        // Serving direction only. `WeDialed` is this seat's own dial leg: for the
        // agent the registry caches it at exactly one entry per peer by
        // construction, and an inference request of ours is the peer's to count.
        let bound: Option<(usize, &'static [u8])> = match (kind, direction) {
            (ConnKind::SshAgent, Direction::TheyDialed) => Some((
                crate::ssh_agent::AGENT_PEER_CONNECTION_LIMIT,
                b"agent-connection-limit",
            )),
            (ConnKind::Inference, Direction::TheyDialed) => Some((
                inference::MEMBER_CONNECTION_LIMIT,
                b"inference-connection-limit",
            )),
            _ => None,
        };
        if let Some((cap, reason)) = bound {
            let serving = self
                .registry
                .get(&conn.peer_id())
                .map(|conns| {
                    conns
                        .iter()
                        .filter(|c| c.kind == kind && c.direction == Direction::TheyDialed)
                        .count()
                })
                .unwrap_or(0);
            if serving >= cap {
                tracing::warn!(
                    target: "mesh",
                    peer = %hex(&conn.peer_id()),
                    kind = ?kind,
                    serving,
                    cap,
                    "connection over the per-peer bound; closing without registering"
                );
                conn.close(CLOSE_PROTOCOL_ERROR, reason);
                return None;
            }
        }
        let peer = conn.peer_id();
        let id = self.next_conn_id;
        self.next_conn_id += 1;
        let key = ConnKey { peer, id };
        let machine = ConnMachine::new(self.thresholds());
        let seat_closing = CancellationToken::new();
        self.registry.entry(peer).or_default().push(SupervisedConn {
            id,
            conn: Held::Candidate(conn),
            direction,
            kind,
            machine,
            admitted_services: Vec::new(),
            served_keys: Vec::new(),
            seat_closing: seat_closing.clone(),
            last_rtt: None,
        });
        tracing::info!(target: "mesh", peer = %hex(&peer), direction = %direction, "conn_registered");
        #[cfg(test)]
        self.tap(TapEvent::Registered {
            peer,
            direction: match direction {
                Direction::WeDialed => "we_dialed",
                Direction::TheyDialed => "they_dialed",
            },
        });
        // Insert, check, start: a peer revoked, or either end left without its
        // key, between admission and this insert is torn down here, by the SAME
        // decision and path the sweep uses, before any task below exists to
        // serve it or to speak to it. The every-tick sweep remains the
        // load-bearing guarantee. A poisoned lock refuses.
        let refused = self.authorized.read().map_or(Some(Input::Revoked), |s| {
            connection_close(&s, &self.local_id, &peer, direction, now_unix())
        });
        if let Some(why) = refused {
            self.terminate(key, why, None);
            return None;
        }
        let Some(conn) = self.approve(key) else {
            tracing::error!(target: "mesh", peer = %hex(&peer), "candidate of another bind; closing");
            self.terminate(
                key,
                Input::TransportError("candidate of another bind".into()),
                Some((CLOSE_PROTOCOL_ERROR, b"foreign-candidate")),
            );
            return None;
        };
        let usable = conn.clone();
        // Every serving task below asks the installed set again, per request
        // and per send, through this one gate (`crate::carrier`).
        let gate = CarrierGate::new(peer, self.authorized.clone());
        match serving {
            Serving::Nothing if kind == ConnKind::Presence => {
                self.emit_presence(peer, "connected");
                self.serve(keepalive::pinger(
                    conn.clone(),
                    key,
                    self.keepalive.interval,
                    self.tx.clone(),
                    gate.clone(),
                ));
                self.serve(keepalive::attendant(
                    conn.clone(),
                    key,
                    self.tx.clone(),
                    gate,
                ));
                self.serve(keepalive::watcher(conn, key, self.tx.clone()));
            }
            // An OUTBOUND connection of any other kind: the watcher keeps
            // registry cleanup uniform; the dial leg owns the streams, and a
            // request-scoped one (stoa, inference) closes the connection when
            // its one request ends.
            Serving::Nothing => {
                self.serve(keepalive::watcher(conn, key, self.tx.clone()));
            }
            Serving::Stoa(handler) => {
                // The watcher (protocol-neutral: awaits closure, reports the
                // cause) keeps registry cleanup uniform; the serving loop
                // handles request streams until the connection dies.
                self.serve(keepalive::watcher(conn.clone(), key, self.tx.clone()));
                self.serve(stoa::serve_conn(conn, handler.behind(gate)));
            }
            Serving::Inference(handler) => {
                let room = self.inference_rooms.of(peer);
                self.serve(keepalive::watcher(conn.clone(), key, self.tx.clone()));
                self.serve(inference::serve_inference_conn(
                    conn,
                    handler.behind(gate),
                    room,
                    inference::IDLE_CONNECTION_LINGER,
                ));
            }
            Serving::Coord(state) => {
                // The watcher keeps registry cleanup uniform; the shared
                // serving loop pumps the coord bytes (the loop never does).
                // Teardown is registry-owned (shutdown + sweeps close the
                // connection), so the serve task gets a token that never
                // fires; its epoch-watch revoked-close is the fast path,
                // the every-tick sweep the load-bearing backstop.
                self.serve(keepalive::watcher(conn.clone(), key, self.tx.clone()));
                self.serve(coord_server::serve_conn(
                    state,
                    Arc::new(LoopInstallSink {
                        tx: self.tx.clone(),
                    }),
                    conn,
                    CancellationToken::new(),
                    CarrierPolicy::Seat,
                ));
            }
            Serving::SshAgent(handler) => {
                // The watcher keeps registry cleanup uniform; the serve task
                // owns agent streams. It holds `key` + a `tx` so an allowed
                // signature's key can record itself on THIS entry (the
                // sweep's retention input), and the per-peer slot Arc so the
                // stream bound is consulted in its accept loop — the one
                // place that can see a peer's streams across connections.
                let slots = self
                    .agent_slots
                    .entry(peer)
                    .or_insert_with(|| {
                        Arc::new(crate::ssh_agent::AgentPeerSlots::new(
                            crate::ssh_agent::AGENT_PEER_STREAM_LIMIT,
                        ))
                    })
                    .clone();
                self.serve(keepalive::watcher(conn.clone(), key, self.tx.clone()));
                self.serve(crate::ssh_agent::serve_ssh_agent_conn(
                    conn,
                    handler.behind(gate),
                    key,
                    slots,
                    self.tx.clone(),
                    seat_closing,
                ));
            }
            Serving::Ssh(handler) => {
                // The watcher keeps registry cleanup uniform; the serve task
                // owns admission streams. It holds `key` + a `tx` so an
                // accepted stream can record itself on THIS entry — the
                // sweep's retention input (the `LoopInstallSink` precedent for
                // a spawned serve task holding a send handle).
                self.serve(keepalive::watcher(conn.clone(), key, self.tx.clone()));
                self.serve(crate::ssh::serve_ssh_conn(
                    conn,
                    handler.behind(gate),
                    key,
                    self.tx.clone(),
                ));
            }
        }
        Some(usable)
    }

    /// The usable connection of an entry whose check just passed. The candidate
    /// is promoted here, and its entry holds the result from now on.
    /// `None` is unreachable: one bind feeds this loop and gave it its
    /// registrar.
    fn approve(&mut self, key: ConnKey) -> Option<Arc<dyn MeshConn>> {
        let entry = self
            .registry
            .get_mut(&key.peer)?
            .iter_mut()
            .find(|c| c.id == key.id)?;
        if let Held::Candidate(candidate) = &entry.conn {
            entry.conn = Held::Usable(self.registrar.promote(candidate)?);
        }
        entry.conn.usable().cloned()
    }

    /// Start one task of an approved connection. Every one starts here, so a
    /// test can count those that began to run.
    fn serve(&mut self, task: impl Future<Output = ()> + Send + 'static) {
        #[cfg(test)]
        let task = {
            let started = self.serving_started.clone();
            async move {
                started.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                task.await
            }
        };
        self.tasks.spawn(task);
    }

    pub(crate) fn on_event(&mut self, ev: Event) {
        match ev {
            Event::Accepted(candidate) => {
                self.register(Arc::new(candidate));
            }
            Event::Dialed { peer, conn } => {
                if let Some(state) = self.redial.get_mut(&peer) {
                    state.attempt = 0;
                    state.inflight = false;
                }
                self.register(Arc::new(conn));
            }
            Event::DialFailed { peer, attempted } => {
                if let Some(state) = self.redial.get_mut(&peer) {
                    state.inflight = false;
                    if attempted {
                        // Saturate well past the 60 s backoff cap.
                        state.attempt = state.attempt.saturating_add(1).min(16);
                    }
                }
            }
            Event::Pong { key, rtt } => {
                let Some(step) = self.with_entry(key, |e| {
                    e.last_rtt = Some(rtt);
                    e.machine.on_input(Input::Pong)
                }) else {
                    return;
                };
                if step.transition.is_some() {
                    self.emit_presence(key.peer, "pong");
                }
            }
            Event::PathReportTick { key } => self.emit_path_report(key),
            Event::MissedPing { key } => {
                let Some((step, misses)) = self.with_entry(key, |e| {
                    (e.machine.on_input(Input::MissedPing), e.machine.misses())
                }) else {
                    return;
                };
                match step.transition.as_ref().map(|(_, to)| to) {
                    Some(ConnHealth::Gone(_)) => self.remove_and_report(key, step.close),
                    Some(ConnHealth::Degraded) => {
                        self.emit_presence(key.peer, &format!("keepalive_missed({misses})"));
                    }
                    _ => {}
                }
            }
            Event::KeepaliveViolation { key } => {
                self.terminate(
                    key,
                    Input::TransportError("keepalive protocol violation".into()),
                    Some((CLOSE_PROTOCOL_ERROR, b"protocol-error" as &[u8])),
                );
            }
            Event::Closed { key, cause } => {
                // A key no longer registered was torn down locally (the
                // teardown path already reported it); keys are never reused,
                // so dropping is safe and idempotent.
                let input = match cause {
                    CloseCause::Peer { code, reason } => Input::PeerClosed {
                        code,
                        reason: String::from_utf8_lossy(&reason).into_owned(),
                    },
                    CloseCause::Transport(e) => Input::TransportError(e),
                    // We closed it outside a teardown path (endpoint drop,
                    // or a request-scoped connection's close, stoa's or
                    // inference's): fold into the local-shutdown shape.
                    CloseCause::Local => Input::LocalShutdown,
                };
                self.terminate(key, input, None);
            }
            Event::CoordinatorSnapshot { bytes } => {
                // The coordinator source into the ONE gate. On install,
                // sweep IMMEDIATELY — a coordinator-delivered revocation
                // must not wait out a poll tick (the every-tick sweep
                // remains the load-bearing backstop).
                let now = now_unix();
                if self
                    .try_install(&bytes, SnapshotSource::Coordinator, now)
                    .installed()
                {
                    self.sweep(now);
                }
            }
            Event::InboundPublish { bytes, reply } => {
                // The inbound-publish source into the ONE gate
                // (byzantion/5.4) — coordinator-source parity: an installed
                // publish sweeps immediately (a published revocation must
                // not wait out a poll tick). The disposition rides back to
                // the serving task's response frame.
                let now = now_unix();
                let disposition = self.try_install(&bytes, SnapshotSource::Publish, now);
                if disposition.installed() {
                    self.sweep(now);
                }
                let _ = reply.send(disposition);
            }
            Event::HostResumed { slept } => self.retire_dial_caches_after_sleep(slept),
            Event::GrantSetInstalled => {
                // The grant plane's install-triggered sweep (gortyn/1.1 Chunk
                // D): the daemon fires this AFTER `install_if_greater`
                // swapped the plane's set, so the retention predicate the
                // sweep consults already answers against the new set. Same
                // posture as the two snapshot arms above — a revocation must
                // not wait out a poll tick; the every-tick sweep stays the
                // backstop. Idempotent by construction: the sweep re-derives
                // everything from live state, so a spurious wake closes
                // nothing a tick would not have.
                self.sweep(now_unix());
            }
            Event::DirectoryListing { source, entries } => {
                // A listing from a coordinator that is no longer a member
                // (one in flight when the install removed it, t13/92) adds
                // nothing: its slice was pruned, and a non-member's rows
                // must not derive dials.
                if !self.coordinator_admitted(&source) {
                    tracing::debug!(target: "mesh", coordinator = %hex(&source), "directory listing from a non-member dropped");
                    return;
                }
                // Advisory; malformed ids are dropped (the directory can
                // never widen anything — membership gates at dial AND
                // admission). Replaced per SOURCE, not wholesale (M8/R29),
                // and length-capped: a listing is remote-supplied and had no
                // bound of any kind.
                let over = entries
                    .len()
                    .saturating_sub(MAX_DIRECTORY_ENTRIES_PER_LISTING);
                if over > 0 {
                    tracing::warn!(
                        target: "mesh",
                        coordinator = %hex(&source),
                        dropped = over,
                        cap = MAX_DIRECTORY_ENTRIES_PER_LISTING,
                        "directory_listing_truncated"
                    );
                }
                let slice: HashMap<MeshId, DirEntry> = entries
                    .into_iter()
                    .take(MAX_DIRECTORY_ENTRIES_PER_LISTING)
                    .filter_map(|e| {
                        let id: MeshId = e.endpoint_id.as_slice().try_into().ok()?;
                        Some((
                            id,
                            DirEntry {
                                presence: e.services.iter().any(|s| s == crate::PRESENCE_SERVICE),
                                inference: e.services.iter().any(|s| s == crate::INFERENCE_SERVICE),
                                coord: e.services.iter().any(|s| s == crate::COORD_SERVICE),
                                relay_url: e.relay_url,
                            },
                        ))
                    })
                    .collect();
                if slice.is_empty() {
                    // An empty listing is this coordinator saying "I know of
                    // nobody" — it clears ITS slice and nothing else.
                    self.directory.remove(&source);
                } else {
                    self.directory.insert(source, slice);
                }
                #[cfg(test)]
                self.tap(TapEvent::Directory {
                    ids: self.directory_union().keys().copied().collect(),
                });
            }
            Event::StoaCall {
                peer_device_uuid,
                grant_payload,
                on_behalf_of,
                ttl_secs,
                op,
                reply,
            } => self.handle_stoa_call(
                peer_device_uuid,
                grant_payload,
                on_behalf_of,
                ttl_secs,
                op,
                reply,
            ),
            Event::PeerStatuses { reply } => {
                let _ = reply.send(self.peer_statuses());
            }
            Event::MeshStatus { reply } => {
                let _ = reply.send(self.mesh_status());
            }
            Event::CoordinatorSession { id, connected } => {
                if connected {
                    self.coordinator_sessions.insert(id);
                } else {
                    self.coordinator_sessions.remove(&id);
                }
            }
            Event::SetRelayAuth { token } => self.set_relay_auth(token),
            Event::RelayRebound {
                token,
                relay_bound,
                ok,
            } => {
                if ok {
                    self.relay_auth_bound = token;
                    self.relay_transport_bound = relay_bound;
                }
            }
            Event::InferenceDial {
                peer_device_uuid,
                grant_payload,
                on_behalf_of,
                ttl_secs,
                reply,
            } => {
                // The StoaCall discipline: mint + set/address resolution in
                // the loop (the key never leaves it), then spawn the dial
                // leg — which registers the connection and hands the stream
                // to the client's pump. The loop never pumps.
                match self.mint_for_peer(&peer_device_uuid, grant_payload, on_behalf_of, ttl_secs) {
                    Err(e) => {
                        let _ = reply.send(Err(e));
                    }
                    Ok((envelope, audience, relay_url, hints)) => {
                        self.tasks.spawn(inference::dial(
                            self.transport.clone(),
                            audience,
                            relay_url,
                            hints,
                            envelope,
                            self.tx.clone(),
                            reply,
                        ));
                    }
                }
            }
            Event::RequestOutbound { conn, registered } => {
                // A failed send means the leg is gone. Its guard has closed
                // the connection, so the watcher removes the entry.
                let _ = registered.send(self.register(conn));
            }
            #[cfg(any(test, feature = "test-registry-count"))]
            Event::InferenceConnCount { reply } => {
                let count = self
                    .registry
                    .values()
                    .flatten()
                    .filter(|c| c.kind == ConnKind::Inference)
                    .count();
                let _ = reply.send(count);
            }
            Event::SshDial {
                peer_device_uuid,
                target_service,
                reply,
            } => {
                // The InferenceDial discipline MINUS the mint: membership +
                // address resolution in the loop, then spawn the dial leg —
                // which registers or coalesces any fresh physical candidate
                // and hands the raw stream to the client's pump. The loop
                // never pumps.
                let audience = self
                    .authorized
                    .read()
                    .unwrap_or_else(PoisonError::into_inner)
                    .endpoint_of(&peer_device_uuid);
                match audience {
                    None => {
                        let _ = reply.send(Err(MeshCallError::UnknownPeer(peer_device_uuid)));
                    }
                    Some(audience) => {
                        let cached = self.live_dialed_ssh(audience).map(|(_, conn)| conn);
                        // The peer's other connections, any kind: the leg
                        // logs their receive count beside the cached one's
                        // (observation only, rr-t13-12-4).
                        let others = match &cached {
                            None => Vec::new(),
                            Some(cached) => self
                                .registry
                                .get(&audience)
                                .into_iter()
                                .flatten()
                                .filter_map(|e| e.conn.usable().cloned())
                                .filter(|c| !Arc::ptr_eq(cached, c))
                                .collect(),
                        };
                        let (relay_url, hints) = self.address_for_peer(audience);
                        self.tasks.spawn(crate::ssh::dial(
                            self.transport.clone(),
                            audience,
                            relay_url,
                            hints,
                            cached,
                            others,
                            target_service,
                            self.tx.clone(),
                            reply,
                        ));
                    }
                }
            }
            Event::SshOutbound {
                conn,
                stale,
                registered,
            } => {
                let candidate = conn.clone();
                let selected = self.select_dialed_ssh(conn, stale);
                // A failed send means the dial leg was torn down after this
                // event was queued. A retained candidate belongs to the
                // registry, and a rejected one was already closed; only a
                // never-registered losing candidate needs cleanup here.
                if let Err(Some(selected)) = registered.send(selected)
                    && !candidate.is(&selected)
                {
                    candidate.close(CLOSE_SHUTDOWN, b"ssh-cache-coalesced");
                }
            }
            Event::SshAdmitted {
                key,
                target_service,
            } => {
                // A missing entry means the sweep or a close already removed
                // the connection between the admit and this message; the
                // stream's park dies with it, so there is nothing to record.
                let recorded = self
                    .with_entry(key, |e| {
                        // THE load-bearing half of the sweep landmine's defense.
                        // The grant clause only ever fires on a connection with a
                        // non-empty `admitted_services`, so what actually keeps
                        // ssh admission policy off presence/stoa/coord/inference is
                        // that their lists stay EMPTY — not the clause's own
                        // `ConnKind::Ssh` conjunct, which is unreachable
                        // belt-and-braces while this guard holds. Enforced here,
                        // at the one place the list can be written, rather than
                        // left to the sender: `serve_ssh_conn` is the only current
                        // sender, and "the only caller is careful" is not a
                        // property a reviewer can check.
                        //
                        // The direction half (gortyn/2.1 P2-1) guards the
                        // dialer's own OUTBOUND entry the same way: only a
                        // serving-side (`TheyDialed`) ssh connection runs a
                        // serve task, so only one can legitimately admit — an
                        // admission aimed at a `WeDialed` entry is a bug, and
                        // recording it would put the dialer's connection in
                        // front of the sweep's grant clause but for that
                        // clause's own direction conjunct.
                        if e.kind != ConnKind::Ssh || e.direction != Direction::TheyDialed {
                            tracing::warn!(
                                target: "mesh",
                                peer = %hex(&key.peer),
                                "ssh admission recorded against a non-serving connection; ignoring"
                            );
                            return false;
                        }
                        if !e.admitted_services.contains(&target_service) {
                            e.admitted_services.push(target_service.clone());
                        }
                        true
                    })
                    .unwrap_or(false);
                if recorded {
                    // The install wake can overtake an async admission before
                    // this event is enqueued. Sweep after recording too, so
                    // both event orders consult the new set with the admitted
                    // service visible. Idempotence makes the common
                    // admission-before-wake ordering harmlessly redundant.
                    self.sweep(now_unix());
                }
            }
            Event::SshAgentKeyServed { key, key_fp, ack } => {
                let answer = self.record_served_key(key, key_fp);
                // A failed send means the requesting stream is gone. Its
                // record stands either way — the sweep is what acts on it,
                // and a record for a connection that outlived its stream is
                // exactly what key-granular retention is for.
                let _ = ack.send(answer);
            }
            Event::AgentDial {
                peer_device_uuid,
                open,
                stale,
                reply,
            } => {
                // The `SshDial` discipline, minus the mint: membership +
                // address resolution in the loop, then a leg, which hands the
                // accepted stream to the caller. A fresh leg registers or
                // coalesces its candidate first; a `reuse` leg that misses
                // comes back through this arm with `stale` set. The loop
                // never drives agent frames.
                let audience = self
                    .authorized
                    .read()
                    .unwrap_or_else(PoisonError::into_inner)
                    .endpoint_of(&peer_device_uuid);
                match audience {
                    None => {
                        let _ = reply.send(Err(MeshCallError::UnknownPeer(peer_device_uuid)));
                    }
                    Some(audience) => {
                        if let Some(conn) = self.reusable_agent(audience, stale.as_ref()) {
                            self.tasks.spawn(crate::ssh_agent::reuse(
                                conn,
                                stale.is_some(),
                                peer_device_uuid,
                                open,
                                self.tx.clone(),
                                reply,
                            ));
                            return;
                        }
                        // A COLD dial: single-flight per peer. A dial already
                        // in flight will register the canonical this one
                        // should reuse, so park behind it.
                        if let Some((_, parked)) =
                            self.agent_dial_flights.by_peer.get_mut(&audience)
                        {
                            parked.push(ParkedAgentDial {
                                peer_device_uuid,
                                open,
                                stale,
                                reply,
                            });
                            return;
                        }
                        let flight = self.agent_dial_flights.next;
                        self.agent_dial_flights.next += 1;
                        self.agent_dial_flights
                            .by_peer
                            .insert(audience, (flight, Vec::new()));
                        let (relay_url, hints) = self.address_for_peer(audience);
                        let leg = crate::ssh_agent::dial(
                            self.transport.clone(),
                            audience,
                            relay_url,
                            hints,
                            stale,
                            open,
                            self.tx.clone(),
                            reply,
                        );
                        let tx = self.tx.clone();
                        self.tasks.spawn(async move {
                            leg.await;
                            let _ = tx
                                .send(Event::AgentDialSettled {
                                    peer: audience,
                                    flight,
                                })
                                .await;
                        });
                    }
                }
            }
            Event::AgentDialSettled { peer, flight } => {
                // Still in flight means the leg never registered a canonical
                // (AgentOutbound releases the parked dials when it does): the
                // cold dial FAILED. Its parked dials then dial in parallel,
                // unparked — a peer that cannot be reached must not make the
                // n-th caller wait n dial timeouts. For the same reason one
                // that carries a `stale` is not handed that connection again,
                // although it is still registered (the dial that would have
                // replaced it failed): it would miss again and park again.
                //
                // Residual, accepted by the operator (2026-09-23): if the
                // peer recovers within that window, the parallel retries can
                // recreate the very burst the flight exists to prevent (K
                // refusing the extras `agent-connection-limit`). It needs a
                // cold, concurrent burst AND a transient failure that
                // recovers mid-retry, so it is left rather than serialized.
                if self
                    .agent_dial_flights
                    .by_peer
                    .get(&peer)
                    .is_some_and(|(current, _)| *current == flight)
                    && let Some((_, parked)) = self.agent_dial_flights.by_peer.remove(&peer)
                {
                    for dial in parked {
                        if let Some(conn) = self.reusable_agent(peer, dial.stale.as_ref()) {
                            self.tasks.spawn(crate::ssh_agent::reuse(
                                conn,
                                dial.stale.is_some(),
                                dial.peer_device_uuid,
                                dial.open,
                                self.tx.clone(),
                                dial.reply,
                            ));
                            continue;
                        }
                        let (relay_url, hints) = self.address_for_peer(peer);
                        self.tasks.spawn(crate::ssh_agent::dial(
                            self.transport.clone(),
                            peer,
                            relay_url,
                            hints,
                            dial.stale,
                            dial.open,
                            self.tx.clone(),
                            dial.reply,
                        ));
                    }
                }
            }
            Event::AgentOutbound {
                conn,
                stale,
                registered,
            } => {
                let candidate = conn.clone();
                let peer = candidate.peer_id();
                let selected = self.select_dialed_agent(conn, stale);
                let canonical = selected.is_some();
                // A failed send means the dial leg was torn down after this
                // event was queued. A retained candidate belongs to the
                // registry, and a rejected one was already closed; only a
                // never-registered losing candidate needs cleanup here.
                if let Err(Some(selected)) = registered.send(selected)
                    && !candidate.is(&selected)
                {
                    candidate.close(CLOSE_SHUTDOWN, b"agent-cache-coalesced");
                }
                // The peer has a canonical now: the dials parked behind its
                // cold flight re-run through `AgentDial`, and find it cached.
                // One that carries a `stale` keeps it, so if the canonical is
                // silent too, that is its answer and not another return.
                if canonical
                    && let Some((_, parked)) = self.agent_dial_flights.by_peer.remove(&peer)
                {
                    for dial in parked {
                        self.on_event(Event::AgentDial {
                            peer_device_uuid: dial.peer_device_uuid,
                            open: dial.open,
                            stale: dial.stale,
                            reply: dial.reply,
                        });
                    }
                }
            }
        }
    }

    /// Record one served signing key against a serving agent connection and
    /// re-check it under the CURRENT set — the acknowledged half of
    /// [`crate::ssh_agent::AgentKeySink`].
    ///
    /// Three answers, and the reasoning for each:
    ///
    /// - `Ok(())`: the key is recorded AND the connection survived the
    ///   re-check. Only now may the caller contact the upstream.
    /// - `ConnectionGone` because the entry vanished: the sweep or a close
    ///   removed the connection between the verdict and this message. The
    ///   stream's park dies with it, so there is nothing to record.
    /// - `ConnectionGone` because the record-time re-check CLOSED it: an
    ///   install overtook this record, and the re-check is what keeps the
    ///   connection from being unsweepable with a signature in flight.
    ///
    /// The last two are ONE variant deliberately. The caller's action is
    /// identical (end the stream, never contact the upstream), the close row
    /// is `mesh_closed` either way, and the supervisor's own `conn_closed`
    /// line already distinguishes them by reason — so a second variant would
    /// be a distinction no consumer could act on.
    fn record_served_key(
        &mut self,
        key: ConnKey,
        key_fp: String,
    ) -> Result<(), crate::ssh_agent::AgentKeySinkError> {
        let recorded = self
            .with_entry(key, |e| {
                // THE load-bearing half of the agent sweep clause's defense,
                // and the ssh landmine's lesson applied from birth. The
                // clause only fires on a connection with a non-empty
                // `served_keys`, so what actually keeps agent retention
                // policy off presence/stoa/coord/inference/ssh is that their
                // lists stay EMPTY. Enforced HERE, at the one place the list
                // can be written, rather than left to the sender:
                // `serve_ssh_agent_conn` is the only current sender, and "the
                // only caller is careful" is not a property a reviewer can
                // check.
                //
                // The direction half guards the dialer's own OUTBOUND entry
                // the same way: only a serving (`TheyDialed`) agent
                // connection runs a serve task, so only one can legitimately
                // serve a key — a record aimed at a `WeDialed` entry is a
                // bug, and recording it would put the dialer's connection in
                // front of the sweep's agent clause but for that clause's own
                // direction conjunct.
                if e.kind != ConnKind::SshAgent || e.direction != Direction::TheyDialed {
                    tracing::warn!(
                        target: "mesh",
                        peer = %hex(&key.peer),
                        "agent key recorded against a non-serving connection; ignoring"
                    );
                    return false;
                }
                if !e.served_keys.contains(&key_fp) {
                    e.served_keys.push(key_fp.clone());
                }
                true
            })
            .unwrap_or(false);
        if !recorded {
            // Either the entry is gone, or the guard refused it. A guard
            // refusal is a BUG rather than a revocation, but answering `Ok`
            // would be a fail-open — an unrecorded key is an unsweepable
            // signature — so both answer the same fail-closed way.
            return Err(crate::ssh_agent::AgentKeySinkError::ConnectionGone);
        }
        // The record-time re-check. An install wake can overtake this event,
        // so re-checking here is what closes the inverse ordering: whichever
        // of the two reaches the loop first, one of them judges THIS
        // connection with the key visible. Only this connection: every other
        // one's standing is unchanged by this record, and the install wake
        // (or the next tick) sweeps them all — a full sweep here would run on
        // the loop, on the sign's critical path, once per served key
        // (gortyn/4.6 review F-104). Idempotent, so the common
        // record-before-wake ordering is harmlessly redundant.
        self.recheck_agent_conn(key, now_unix());
        if self.with_entry(key, |_| ()).is_some() {
            Ok(())
        } else {
            Err(crate::ssh_agent::AgentKeySinkError::ConnectionGone)
        }
    }

    /// `sweep()`'s clauses, in its order, for ONE serving agent connection:
    /// membership and the peer's capability key, the relay ceiling, then key
    /// coverage. (The ssh grant clause is scoped to `ConnKind::Ssh` and never
    /// applies here.) The predicates are the sweep's own (`membership_close`,
    /// `relay_deauthorized`, `agent_coverage_close`), so the two cannot
    /// disagree; this seat's own membership is derived inside
    /// `agent_coverage_close`, from the same set and instant the handler is
    /// given. Every term is judged at the `now` it is given, as the sweep's
    /// are, so a test can drive it at an instant the wall clock has not reached.
    fn recheck_agent_conn(&mut self, key: ConnKey, now: u64) {
        let input = {
            let Some(c) = self
                .registry
                .get(&key.peer)
                .and_then(|conns| conns.iter().find(|c| c.id == key.id))
            else {
                return;
            };
            let set = self
                .authorized
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            let ceiling = self.ceiling.read().unwrap_or_else(PoisonError::into_inner);
            // One instant for every term, as the sweep's: the peer's
            // membership, the handler's answer and this seat's own membership.
            if let Some(why) = membership_close(&set, &key.peer, now) {
                Some(why)
            } else if ceiling.active() && relay_deauthorized(c, &ceiling) {
                Some(Input::RelayDeauthorized)
            } else {
                self.ssh_agent_handler
                    .as_ref()
                    .and_then(|h| agent_coverage_close(h, key.peer, c, &set, now, self.local_id))
            }
        };
        if let Some(input) = input {
            self.terminate(key, input, None);
        }
    }

    /// The per-peer dialed-agent-conn cache IS the registry (the
    /// `live_dialed_ssh` twin): the ONE `ConnKind::SshAgent` +
    /// `Direction::WeDialed` entry for the peer.
    fn live_dialed_agent(&self, peer: MeshId) -> Option<(ConnKey, Arc<dyn MeshConn>)> {
        let entry = self
            .registry
            .get(&peer)?
            .iter()
            .find(|c| c.kind == ConnKind::SshAgent && c.direction == Direction::WeDialed)?;
        Some((ConnKey { peer, id: entry.id }, entry.conn.usable()?.clone()))
    }

    /// The live cached agent connection a request may ride: any but the one it
    /// already missed on (`stale`), which stays registered until a fresh
    /// connection replaces it.
    ///
    /// So a request that arrives while that fresh dial is under way is still
    /// handed the old connection, and can wait on it before it joins the dial:
    /// 10 s if nothing is heard on it, up to 30 s if it is heard but opens no
    /// stream. A fresh connection that registers meanwhile closes the old one,
    /// which ends that wait. Accepted: parking it at once would keep it off a
    /// connection that may have recovered, and would lengthen its longest wait
    /// when the dial fails.
    fn reusable_agent(
        &self,
        peer: MeshId,
        stale: Option<&Arc<dyn MeshConn>>,
    ) -> Option<Arc<dyn MeshConn>> {
        let (_, conn) = self.live_dialed_agent(peer)?;
        (!stale.is_some_and(|missed| Arc::ptr_eq(missed, &conn))).then_some(conn)
    }

    /// Select the ONE supervised outbound agent connection a fresh dial leg
    /// may use — `select_dialed_ssh`'s reasoning verbatim: only an exact
    /// pointer match permits replacing a canonical entry, so a late failure
    /// cannot tear down a newer winner.
    fn select_dialed_agent(
        &mut self,
        candidate: Arc<Candidate>,
        stale: Option<Arc<dyn MeshConn>>,
    ) -> Option<Arc<dyn MeshConn>> {
        let peer = candidate.peer_id();
        if let Some((key, canonical)) = self.live_dialed_agent(peer) {
            if stale
                .as_ref()
                .is_some_and(|failed| Arc::ptr_eq(failed, &canonical))
            {
                self.terminate(
                    key,
                    Input::TransportError("agent cached connection did not answer".into()),
                    Some((CLOSE_SHUTDOWN, b"agent-cache-stale")),
                );
            } else {
                return Some(canonical);
            }
        }
        self.register(candidate)
    }

    /// The point-in-time status snapshot (byzantion/4.2): one row per peer
    /// with at least one supervised connection. Presence derives from
    /// PRESENCE connections only (the `emit_presence` fold); RTT and
    /// `path_changes` read [`proxenos_ipc::PathMetrics`] via `conn.path()`
    /// at snapshot time (the recorded in-process consumer). A peer whose
    /// device UUID is not resolvable in the CURRENT installed set is
    /// omitted — a mid-sweep race, fail-closed (the puller must never key a
    /// slice by anything but set-resolved identity).
    fn peer_statuses(&self) -> Vec<PeerStatus> {
        let set = self
            .authorized
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        self.registry
            .iter()
            .filter_map(|(peer, conns)| {
                let device_uuid = set.device_uuid_of(peer)?.to_string();
                let present = matches!(
                    derive_peer(
                        conns
                            .iter()
                            .filter(|c| c.kind == ConnKind::Presence)
                            .map(|c| c.machine.health()),
                    ),
                    PeerPresence::Up | PeerPresence::Degraded
                );
                let metrics: Vec<_> = conns
                    .iter()
                    .filter(|c| c.kind == ConnKind::Presence)
                    .map(|c| c.conn.path())
                    .collect();
                let rtt_ms = metrics
                    .iter()
                    .filter_map(|m| m.rtt_ms)
                    .min_by(|a, b| a.total_cmp(b));
                let path_changes = metrics.iter().map(|m| m.path_changes).max().unwrap_or(0);
                let advertises_inference = self
                    .directory_entry(peer)
                    .map(|e| e.inference)
                    .unwrap_or(false);
                Some(PeerStatus {
                    device_uuid,
                    endpoint_id: *peer,
                    present,
                    rtt_ms,
                    path_changes,
                    advertises_inference,
                })
            })
            .collect()
    }

    /// The seat's own mesh-status report (byzantion/6.1, ADR 0021 — the
    /// tag-98 body, `enabled = true`): advisory observability assembled from
    /// state the loop already owns plus the two RAM-only 6.1 retentions.
    /// Never dials, never mints, and carries NOTHING about served
    /// coordinator traffic — no fetcher roster, no fetch counts (the ADR
    /// 0020 ZDR posture).
    ///
    /// `peers` renders every NON-SELF member of the current installed set
    /// (a resolvable registry peer is a member by construction, so the
    /// spec's member ∪ registry union collapses here; an unresolvable
    /// registry peer is omitted — the `peer_statuses` fail-closed rule). A
    /// member with no connection history reads `gone` with empty
    /// reason/transition — never an error.
    fn mesh_status(&self) -> proxenos_proto::ipc::QueryMeshStatusResponse {
        use proxenos_proto::ipc as proto;

        let set = self
            .authorized
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let (installed_epoch, installed_bytes) = {
            let installed = self
                .installed
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            (installed.epoch, installed.bytes.clone())
        };

        // Members: decoded verbatim from the installed artifact (the install
        // gate verified it — decode-only here), filtered to the CURRENT
        // authorized set so a revoked member never renders.
        let members: Vec<proto::MeshMemberProto> = installed_bytes
            .as_deref()
            .map(decode_member_payloads)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|p| {
                let id = MeshId::try_from(p.endpoint_id.as_slice()).ok()?;
                set.contains(&id).then(|| proto::MeshMemberProto {
                    device_uuid: p.device_uuid,
                    endpoint_id: p.endpoint_id,
                    capability_pubkey: p.capability_pubkey,
                    user_id: p.user_id,
                    not_after: rfc3339_unix(p.not_after_unix),
                })
            })
            .collect();

        let relays = {
            let ceiling = self.ceiling.read().unwrap_or_else(PoisonError::into_inner);
            proto::MeshRelaysProto {
                authorized: set
                    .relays()
                    .iter()
                    .map(|e| proto::MeshRelayAuthorizedProto {
                        name: e.name.clone(),
                        url: e.url.clone(),
                        roles: e.roles,
                        region: e.region.clone(),
                    })
                    .collect(),
                selection_present: self.relay_selection.is_some(),
                selection: self.relay_selection.clone().unwrap_or_default(),
                effective: ceiling
                    .effective
                    .iter()
                    .map(|r| {
                        // byzantion/10.5a: the RAM-only advisory health, if
                        // this relay has been sampled. Absent = all defaults,
                        // which reads as "no health known" — the same shape an
                        // old writer produces, deliberately.
                        let health = self.relay_health.get(&r.url).cloned().unwrap_or_default();
                        proto::MeshRelayEffectiveProto {
                            name: r.name.clone(),
                            url: r.raw.clone(),
                            gated: health.gated,
                            gate_reason: health.gate_reason,
                            tier: health.tier,
                            tier_expiry: health.tier_expiry,
                        }
                    })
                    .collect(),
                bootstrap_active: !ceiling.active(),
                // The 0→n rebind floor (byzantion/5.3): the ceiling is
                // installed but its relay map stages until the endpoint
                // rebinds with a relay transport.
                staged_rebind: ceiling.active()
                    && !ceiling.effective.is_empty()
                    && !self.relay_transport_bound,
                // byzantion/10.5a as-built: the bootstrap-window rows — the
                // config relays the seat is ACTUALLY homed on at epoch 0,
                // with the same health fold as effective rows. Rendered from
                // `relay_map_belief` (the live-map posture the bind
                // established and the ops maintain), so what the pane shows
                // is what the endpoint holds. This is how the subscribe
                // banner reaches the activation-moment operator: before this
                // list, an epoch-0 seat rendered NO relay rows at all and
                // contract resolution 3's copy could never reach its primary
                // audience. Kept OUT of `effective` on purpose — see the
                // proto comments; live-asserted by the agora twin's
                // `bootstrap_gate_reaches_the_wire_live`.
                bootstrap: if ceiling.active() {
                    vec![]
                } else {
                    self.relay_map_belief
                        .iter()
                        .map(|url| {
                            let health = self.relay_health.get(url).cloned().unwrap_or_default();
                            proto::MeshRelayBootstrapProto {
                                url: url.to_string(),
                                gated: health.gated,
                                gate_reason: health.gate_reason,
                                tier: health.tier,
                                tier_expiry: health.tier_expiry,
                            }
                        })
                        .collect()
                },
            }
        };

        let mut peers: Vec<proto::MeshPeerProto> = set
            .member_ids()
            .filter(|id| **id != self.local_id)
            .map(|id| {
                let record = self.last_presence.get(id);
                let presence = record.map(|r| r.presence).unwrap_or(PeerPresence::Gone);
                // RTT: the best across live PRESENCE connections at report
                // time (the peer_statuses idiom — PathMetrics' recorded
                // in-process consumer); 0 = unmeasured.
                let rtt_ms = self
                    .registry
                    .get(id)
                    .into_iter()
                    .flatten()
                    .filter(|c| c.kind == ConnKind::Presence)
                    .filter_map(|c| c.conn.path().rtt_ms)
                    .min_by(|a, b| a.total_cmp(b))
                    .map(round_rtt)
                    .unwrap_or(0);
                let (path_kind, relay_url) = record
                    .and_then(|r| r.last_path.as_ref())
                    .map(|(kind, url)| {
                        (
                            path_kind_str(*kind).to_string(),
                            url.clone().unwrap_or_default(),
                        )
                    })
                    .unwrap_or_default();
                proto::MeshPeerProto {
                    device_uuid: set.device_uuid_of(id).unwrap_or_default().to_string(),
                    endpoint_id: id.to_vec(),
                    presence: presence.to_string(),
                    gone_reason: record
                        .and_then(|r| r.gone_reason.clone())
                        .unwrap_or_default(),
                    last_transition_at: record.map(|r| rfc3339(r.changed_at)).unwrap_or_default(),
                    rtt_ms,
                    path_kind,
                    relay_url,
                    advertises_inference: self
                        .directory_entry(id)
                        .map(|e| e.inference)
                        .unwrap_or(false),
                }
            })
            .collect();
        // HashSet iteration order is arbitrary; render deterministically.
        peers.sort_by(|a, b| a.device_uuid.cmp(&b.device_uuid));

        // The seat's OWN client-side targets only (static config entries +
        // directory-derived clients; the two sets are disjoint by the
        // reconcile's exclusion rule).
        let mut connections: Vec<proto::MeshCoordinatorConnProto> = self
            .static_coordinator_ids
            .iter()
            .map(|id| (*id, "static"))
            .chain(self.coord_clients.keys().map(|id| (*id, "derived")))
            .map(|(id, origin)| proto::MeshCoordinatorConnProto {
                endpoint_id: id.to_vec(),
                origin: origin.to_string(),
                connected: self.coordinator_sessions.contains(&id),
            })
            .collect();
        connections.sort_by(|a, b| a.endpoint_id.cmp(&b.endpoint_id));

        proto::QueryMeshStatusResponse {
            enabled: true,
            // gortyn/2.2: the daemon's adapter fills the bound sockets — the
            // loop never carries them (they are transport facts fixed at
            // start, not loop state).
            bound_addrs: Vec::new(),
            // The host's last wake is the daemon adapter's too (field 11).
            last_host_resume: None,
            device_uuid: set
                .device_uuid_of(&self.local_id)
                .unwrap_or_default()
                .to_string(),
            endpoint_id: self.local_id.to_vec(),
            installed_epoch,
            members,
            relays: Some(relays),
            peers,
            coordinator: Some(proto::MeshCoordinatorProto {
                serving: self.coord.is_some(),
                // ONE state (ADR 0020): a fetch serves the installed epoch.
                served_epoch: installed_epoch,
                connections,
            }),
            // The LIVE key, deliberately not the snapshot's copy: a rotation
            // lands in the keyfile first, and the words comparison exists for
            // exactly that window.
            local_capability_pubkey: self
                .capability_key
                .as_ref()
                .map(|k| k.public_bytes().to_vec())
                .unwrap_or_default(),
        }
    }

    /// The outbound stoa leg's loop half (byzantion/3.2): refuse without a
    /// capability key (naming the keyfile — the phase-3 rider), resolve
    /// issuer + audience against the CURRENT installed set (the caller names
    /// a stable device UUID; the cert binds the endpoint to dial), mint the
    /// envelope HERE (the key never leaves the loop), then spawn the
    /// dial/round-trip leg so the loop never blocks on the network.
    fn handle_stoa_call(
        &mut self,
        peer_device_uuid: String,
        grant_payload: Vec<u8>,
        on_behalf_of: String,
        ttl_secs: u64,
        op: stoa_request::Op,
        reply: oneshot::Sender<Result<stoa_response::Body, MeshCallError>>,
    ) {
        let (envelope, audience_endpoint, relay_url, hints) =
            match self.mint_for_peer(&peer_device_uuid, grant_payload, on_behalf_of, ttl_secs) {
                Ok(minted) => minted,
                Err(e) => {
                    let _ = reply.send(Err(e));
                    return;
                }
            };
        let frame = StoaRequest {
            envelope: Some(envelope),
            op: Some(op),
        };
        self.tasks.spawn(stoa::call(
            self.transport.clone(),
            audience_endpoint,
            relay_url,
            hints,
            frame,
            self.tx.clone(),
            reply,
        ));
    }

    /// The shared outbound-mint block (byzantion/4.3 — the second caller):
    /// capability-key presence, CURRENT-set audience/issuer resolution, the
    /// envelope mint (the key never leaves the loop), and the dial-address
    /// resolution. The op's TTL window is the caller's (the per-op table
    /// lives in the typed client methods).
    #[allow(clippy::type_complexity)]
    fn mint_for_peer(
        &mut self,
        peer_device_uuid: &str,
        grant_payload: Vec<u8>,
        on_behalf_of: String,
        ttl_secs: u64,
    ) -> Result<(CapabilityEnvelope, MeshId, Option<String>, Vec<SocketAddr>), MeshCallError> {
        let Some(key) = &self.capability_key else {
            return Err(MeshCallError::NoCapabilityKey {
                path: self.capability_key_path.clone(),
            });
        };
        let (audience_endpoint, issuer_device_uuid) = {
            let set = self
                .authorized
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            let Some(audience_endpoint) = set.endpoint_of(peer_device_uuid) else {
                return Err(MeshCallError::UnknownPeer(peer_device_uuid.to_string()));
            };
            let Some(issuer) = set.device_uuid_of(&self.local_id) else {
                return Err(MeshCallError::SelfNotInSet);
            };
            (audience_endpoint, issuer.to_string())
        };
        let now = now_unix();
        let payload = CapabilityEnvelopePayload {
            format_version: 0, // stamped by mint
            grant_payload,
            issuer_device_uuid,
            audience_device_uuid: peer_device_uuid.to_string(),
            issued_at_unix: now,
            // The op's window, pinned by the typed client method (the
            // byzantion/4.2 per-op TTL table).
            expires_at_unix: now + ttl_secs,
            on_behalf_of_session: on_behalf_of,
        };
        let envelope = mint_envelope(key, payload).map_err(|e| MeshCallError::Mint(e.reason()))?;
        let (relay_url, hints) = self.address_for_peer(audience_endpoint);
        Ok((envelope, audience_endpoint, relay_url, hints))
    }

    /// The shared dial-address half of outbound resolution (gortyn/2.1 P2-2
    /// split it out of the mint — ssh dials resolve addresses without
    /// minting): a static entry is the manual override (operator
    /// hints/relay), else the directory's advisory relay URL. No path is
    /// also fine — iroh discovery may still connect; failures surface as
    /// Unreachable. Every caller passes through the ceiling chokepoint here
    /// (byzantion/5.3) — stoa, inference, and ssh dials share this
    /// resolution.
    fn address_for_peer(&mut self, audience_endpoint: MeshId) -> (Option<String>, Vec<SocketAddr>) {
        let (relay_url, hints) = match self.static_peers.iter().find(|p| p.id == audience_endpoint)
        {
            Some(p) => (p.relay_url.clone(), p.hints.clone()),
            None => (
                self.directory_entry(&audience_endpoint)
                    .and_then(|e| e.relay_url.clone()),
                vec![],
            ),
        };
        (self.filter_relay_hint(audience_endpoint, relay_url), hints)
    }

    /// Daemon shutdown: every supervised connection is closed
    /// `(0, b"shutdown")` and reported.
    pub(crate) fn shutdown(&mut self) {
        let keys: Vec<ConnKey> = self
            .registry
            .iter()
            .flat_map(|(peer, conns)| {
                conns.iter().map(|c| ConnKey {
                    peer: *peer,
                    id: c.id,
                })
            })
            .collect();
        for key in keys {
            self.terminate(key, Input::LocalShutdown, None);
        }
    }

    fn with_entry<T>(
        &mut self,
        key: ConnKey,
        f: impl FnOnce(&mut SupervisedConn) -> T,
    ) -> Option<T> {
        self.registry
            .get_mut(&key.peer)
            .and_then(|conns| conns.iter_mut().find(|c| c.id == key.id))
            .map(f)
    }

    /// The per-peer dialed-conn cache (gortyn/2.1 P2-2) IS the registry: the
    /// ONE `ConnKind::Ssh` + `Direction::WeDialed` entry for the peer. The
    /// key lets fresh-dial registration replace an entry whose exact Arc was
    /// proven stale — a failed `open_stream`, or a cached exchange that heard
    /// NOTHING from the peer through `ssh::CACHED_ANSWER_TIMEOUT`
    /// (owed/release-readiness/t13/12; that replacement closes the connection
    /// and every session riding it); pointer identity prevents a late failure
    /// from tearing down a newer winner. A host sleep past [`QUIC_MAX_IDLE`]
    /// retires the entry before any dial (`retire_dial_caches_after_sleep`).
    fn live_dialed_ssh(&self, peer: MeshId) -> Option<(ConnKey, Arc<dyn MeshConn>)> {
        let entry = self
            .registry
            .get(&peer)?
            .iter()
            .find(|c| c.kind == ConnKind::Ssh && c.direction == Direction::WeDialed)?;
        Some((ConnKey { peer, id: entry.id }, entry.conn.usable()?.clone()))
    }

    /// After a host sleep past [`QUIC_MAX_IDLE`], terminate every cached
    /// outbound connection a dial leg reuses — ssh and agent — through the
    /// same stale path a failed cached exchange takes (`ssh-cache-stale` /
    /// `agent-cache-stale`), so the next dial is cold instead of wedging on a
    /// connection the peer already discarded: after a real sleep the dead
    /// connection can still receive datagrams, which defeats the ssh leg's
    /// silence test (the repro's arm 2, 2026-10-29). At the wake rather than
    /// at the next dial: the same cut, one place, and a long-lived caller is
    /// not left on the corpse until its next dial. The sessions riding the
    /// connection are cut; they were already wedged. A sleep at or under the
    /// bound may have left the connection alive, so it is left to the dial
    /// legs. Inbound, stoa and inference entries are no dial cache, and our own
    /// idle timer ends them about 30 s after the wake. A dial that reached the
    /// corpse before this ran (the event lags the wake by up to
    /// `RESUME_WATCH_PERIOD` plus the queue) is not stranded: the terminate
    /// closes the connection under it, and the ssh leg's closed-connection
    /// arm falls through to a fresh dial
    /// (`a_cached_conn_the_peer_closed_falls_through_although_heard`).
    fn retire_dial_caches_after_sleep(&mut self, slept: Duration) {
        if slept <= QUIC_MAX_IDLE {
            return;
        }
        let retired: Vec<(ConnKey, &'static [u8])> = self
            .registry
            .iter()
            .flat_map(|(peer, conns)| {
                conns.iter().filter_map(|c| {
                    let close: &'static [u8] = match (c.kind, c.direction) {
                        (ConnKind::Ssh, Direction::WeDialed) => b"ssh-cache-stale",
                        (ConnKind::SshAgent, Direction::WeDialed) => b"agent-cache-stale",
                        _ => return None,
                    };
                    Some((
                        ConnKey {
                            peer: *peer,
                            id: c.id,
                        },
                        close,
                    ))
                })
            })
            .collect();
        if retired.is_empty() {
            return;
        }
        tracing::info!(
            target: "mesh",
            slept_secs = slept.as_secs(),
            closed = retired.len(),
            "host slept past the QUIC idle timeout; cached ssh and agent connections retired"
        );
        for (key, close) in retired {
            self.terminate(
                key,
                Input::TransportError("host slept past the QUIC idle timeout".into()),
                Some((CLOSE_SHUTDOWN, close)),
            );
        }
    }

    /// Select the ONE supervised outbound ssh connection a fresh dial leg
    /// may use. The first cold candidate registers normally. A racing later
    /// candidate is held outside the registry while the leg proves the
    /// canonical can open its stream; only then is that candidate closed.
    /// If the open fails, the leg re-submits it with `stale = canonical`, and
    /// only an exact pointer match permits replacement. Streams therefore
    /// remain independently multiplexed without allowing parallel cold dials
    /// to leave parallel cached connections behind.
    fn select_dialed_ssh(
        &mut self,
        candidate: Arc<Candidate>,
        stale: Option<Arc<dyn MeshConn>>,
    ) -> Option<Arc<dyn MeshConn>> {
        let peer = candidate.peer_id();
        if let Some((key, canonical)) = self.live_dialed_ssh(peer) {
            if stale
                .as_ref()
                .is_some_and(|failed| Arc::ptr_eq(failed, &canonical))
            {
                // A cached exchange that failed or never answered within
                // its bound (`ssh::dial`'s cached arm) is direct evidence
                // that THIS cached Arc is dying. Remove it now so registering
                // the fallback candidate cannot leave two canonical entries
                // until its watcher event arrives. Close is idempotent at the
                // transport and makes the deterministic stub posture
                // supervised too.
                self.terminate(
                    key,
                    Input::TransportError("ssh cached connection did not answer".into()),
                    Some((CLOSE_SHUTDOWN, b"ssh-cache-stale")),
                );
            } else {
                return Some(canonical);
            }
        }

        self.register(candidate)
    }

    /// Feed a terminal input to the entry's machine, then execute the
    /// resulting teardown. `override_close` replaces the machine's close
    /// directive (the protocol-violation close carries its own code).
    fn terminate(
        &mut self,
        key: ConnKey,
        input: Input,
        override_close: Option<(u32, &'static [u8])>,
    ) {
        let Some(step) = self.with_entry(key, |e| e.machine.on_input(input)) else {
            return;
        };
        self.remove_and_report(key, override_close.or(step.close));
    }

    /// Remove the entry, issue the close (when directed), log `conn_closed`,
    /// and recompute the peer's derived presence.
    fn remove_and_report(&mut self, key: ConnKey, close: Option<(u32, &'static [u8])>) {
        let Some(entry) = self.remove_entry(key) else {
            return;
        };
        if let Some((code, reason)) = close {
            if matches!(entry.machine.health(), ConnHealth::Gone(r) if closed_by_the_seat(r)) {
                entry.seat_closing.cancel();
            }
            entry.conn.close(code, reason);
        }
        let reason = match entry.machine.health() {
            ConnHealth::Gone(r) => r.to_string(),
            // Unreachable: entries are removed only through terminal inputs.
            _ => "unknown".to_string(),
        };
        tracing::info!(
            target: "mesh",
            peer = %hex(&key.peer),
            direction = %entry.direction,
            reason = %reason,
            "conn_closed"
        );
        #[cfg(test)]
        self.tap(TapEvent::Closed {
            peer: key.peer,
            reason: reason.clone(),
        });
        self.emit_presence(key.peer, &reason);
    }

    fn remove_entry(&mut self, key: ConnKey) -> Option<SupervisedConn> {
        let conns = self.registry.get_mut(&key.peer)?;
        let idx = conns.iter().position(|c| c.id == key.id)?;
        let entry = conns.swap_remove(idx);
        let agent_left = conns.iter().any(|c| c.kind == ConnKind::SshAgent);
        if conns.is_empty() {
            self.registry.remove(&key.peer);
        }
        // Prune the peer's agent slot counter once its last agent connection
        // is gone (gortyn/4.1) — but only if no serve task still holds it.
        // This runs BEFORE the connection is closed, so its streams are
        // usually still alive, each holding the counter and possibly the
        // peer's TURN. Pruning then would hand a reconnecting peer a FRESH
        // counter: a second turn and a second stream budget beside the old
        // ones, transiently doubling the P4-26 bound (gortyn/4.6 review
        // F-29). A counter still held is left for the sweep's
        // `prune_agent_slots` to drop once its last holder ends.
        if entry.kind == ConnKind::SshAgent && !agent_left {
            self.prune_agent_slots_of(key.peer);
        }
        Some(entry)
    }

    /// Drop `peer`'s agent slot counter iff no agent connection of it is
    /// registered and nothing but this map holds the counter.
    fn prune_agent_slots_of(&mut self, peer: MeshId) {
        let registered = self
            .registry
            .get(&peer)
            .is_some_and(|conns| conns.iter().any(|c| c.kind == ConnKind::SshAgent));
        if !registered
            && self
                .agent_slots
                .get(&peer)
                .is_some_and(|slots| Arc::strong_count(slots) == 1)
        {
            self.agent_slots.remove(&peer);
        }
    }

    /// The lazy half of the prune: every counter whose peer has no agent
    /// connection left and whose last serve task has ended. Tick-driven
    /// (from `sweep`), so a counter outlives its holders by at most a tick.
    fn prune_agent_slots(&mut self) {
        let peers: Vec<MeshId> = self.agent_slots.keys().copied().collect();
        for peer in peers {
            self.prune_agent_slots_of(peer);
        }
    }

    /// The periodic `path_report` telemetry (byzantion/1.4): one per
    /// supervised connection per keepalive interval, values verbatim from
    /// [`MeshConn::path`] read at emission time (`rtt_ms` is the transport's
    /// smoothed RTT; the keepalive RTT stays on `presence_changed`). DEBUG on
    /// target `mesh` — periodic telemetry, per the contract's level split.
    /// Advisory only, never a state or routing input. A key no longer
    /// registered is a late tick for a torn-down connection — dropped.
    fn emit_path_report(&mut self, key: ConnKey) {
        let Some((kind, direction, m)) =
            self.with_entry(key, |e| (e.kind, e.direction, e.conn.path()))
        else {
            return;
        };
        // The byzantion/6.1 retention: the tick is the ONE sampling site —
        // the last path (kind + relay) is captured here for the status
        // report, presence connections only (the presence discipline), and
        // survives the connection's removal on the peer record.
        if kind == ConnKind::Presence
            && let Some(record) = self.last_presence.get_mut(&key.peer)
        {
            record.last_path = Some((m.path_kind, m.relay_url.clone()));
        }
        let path_kind = path_kind_str(m.path_kind);
        let rtt_ms = m
            .rtt_ms
            .map(|v| format!("{v:.1}"))
            .unwrap_or_else(|| "-".to_string());
        let relay_url = m.relay_url.unwrap_or_else(|| "-".to_string());
        tracing::debug!(
            target: "mesh",
            peer = %hex(&key.peer),
            direction = %direction,
            path_kind = %path_kind,
            rtt_ms = %rtt_ms,
            relay_url = %relay_url,
            "path_report"
        );
        #[cfg(test)]
        self.tap(TapEvent::PathReport {
            peer: key.peer,
            direction: match direction {
                Direction::WeDialed => "we_dialed",
                Direction::TheyDialed => "they_dialed",
            },
            path_kind,
            rtt_ms,
            relay_url,
        });
    }

    /// Recompute the peer's derived presence and log `presence_changed` if it
    /// moved. `reason` is the observation that triggered the recompute.
    /// Presence derives from PRESENCE connections only (byzantion/3.2): stoa
    /// connections are request-scoped transport, never a liveness signal.
    fn emit_presence(&mut self, peer: MeshId, reason: &str) {
        let now = self
            .registry
            .get(&peer)
            .map(|conns| {
                derive_peer(
                    conns
                        .iter()
                        .filter(|c| c.kind == ConnKind::Presence)
                        .map(|c| c.machine.health()),
                )
            })
            .unwrap_or(PeerPresence::Gone);
        let before = self
            .last_presence
            .get(&peer)
            .map(|r| r.presence)
            .unwrap_or(PeerPresence::Gone);
        if now == before {
            return;
        }
        // Advisory context only: the best RTT among the peer's live conns.
        let rtt_ms = self
            .registry
            .get(&peer)
            .and_then(|conns| conns.iter().filter_map(|c| c.last_rtt).min())
            .map(|d| d.as_secs_f64() * 1000.0);
        tracing::info!(
            target: "mesh",
            peer = %hex(&peer),
            from = %before,
            to = %now,
            reason = %reason,
            rtt_ms = rtt_ms.map(|v| format!("{v:.1}")).as_deref().unwrap_or("-"),
            "presence_changed"
        );
        #[cfg(test)]
        self.tap(TapEvent::Presence {
            peer,
            from: before.to_string(),
            to: now.to_string(),
            reason: reason.to_string(),
        });
        // The byzantion/6.1 retention: stamp the fold move. On a move to
        // Gone the triggering `reason` IS the GoneReason display string
        // (every Gone fold arrives via `remove_and_report`); on any other
        // move the reason is an observation, not a terminal cause.
        let record = self.last_presence.entry(peer).or_insert(PeerRecord {
            presence: now,
            changed_at: time::OffsetDateTime::now_utc(),
            gone_reason: None,
            last_path: None,
        });
        record.presence = now;
        record.changed_at = time::OffsetDateTime::now_utc();
        record.gone_reason = (now == PeerPresence::Gone).then(|| reason.to_string());
    }
}

/// The bound on one outbound redial attempt, presence and coordinator alike.
/// A dial that never resolves would park its loop for good — no retry, no log
/// line (suspected in future/0157's stalled run; unconfirmed, and why a dial
/// would hang is still open). Past the bound the attempt counts as a failure and the
/// caller's backoff re-dials.
pub(crate) const DIAL_BOUND: Duration = Duration::from_secs(30);
const _: () = assert!(DIAL_BOUND.as_nanos() <= proxenos_ipc::INBOUND_HANDSHAKE_DEADLINE.as_nanos());

/// How long a stopping seat's leaf tasks have to end before they are aborted.
const STOP_DRAIN_BOUND: Duration = Duration::from_secs(5);

/// How long, at most, a stopping seat waits for its endpoint's close. Shorter
/// than agora's 3 s: the wait falls inside [`STOP_DRAIN_BOUND`], and the
/// daemon closes its store only after this loop has ended. Provisional and
/// unmeasured.
const STOP_CLOSE_BOUND: Duration = Duration::from_secs(1);

/// Awaits a stopping seat's endpoint `close` for at most [`STOP_CLOSE_BOUND`]
/// and never past `drain_ends`, then returns whether or not it finished: the
/// library's own wait for its peers has no bound. With no time left the close
/// is still polled once, which starts it.
async fn close_by(drain_ends: tokio::time::Instant, close: impl std::future::Future<Output = ()>) {
    let by = drain_ends.min(tokio::time::Instant::now() + STOP_CLOSE_BOUND);
    let _ = tokio::time::timeout_at(by, close).await;
}

/// Exponential redial backoff: attempt 0 dials immediately; failures back off
/// 1 s → 60 s (capped), jittered by up to +25% so a fleet of dialers does not
/// synchronize.
pub(crate) fn backoff_delay(attempt: u32) -> Duration {
    if attempt == 0 {
        return Duration::ZERO;
    }
    let base_secs = (1u64 << (attempt - 1).min(6)).min(60);
    let jitter_ms = rand_core::RngCore::next_u64(&mut rand_core::OsRng) % (base_secs * 250 + 1);
    Duration::from_secs(base_secs) + Duration::from_millis(jitter_ms)
}

/// Decode the installed snapshot's cert payloads (byzantion/6.1). The bytes
/// were VERIFIED by the install gate — this is decode-only, mirroring the
/// verify side's tolerance: an individually-undecodable cert drops silently
/// (it was never admitted), and undecodable snapshot bytes yield the empty
/// list (structurally impossible past the gate).
fn decode_member_payloads(bytes: &[u8]) -> Vec<CertPayload> {
    let Ok(signed) = SignedSnapshot::decode(bytes) else {
        return vec![];
    };
    let Ok(payload) = SnapshotPayload::decode(signed.payload.as_slice()) else {
        return vec![];
    };
    payload
        .certs
        .iter()
        .filter_map(|c| CertPayload::decode(c.payload.as_slice()).ok())
        .collect()
}

/// RFC 3339 'Z' for the wire (the house time convention); empty only on a
/// format failure, which `Rfc3339` over UTC cannot produce.
fn rfc3339(t: time::OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

/// RFC 3339 'Z' from a cert's unix seconds; empty on an out-of-range value
/// rather than a panic in the report path.
fn rfc3339_unix(secs: u64) -> String {
    i64::try_from(secs)
        .ok()
        .and_then(|s| time::OffsetDateTime::from_unix_timestamp(s).ok())
        .map(rfc3339)
        .unwrap_or_default()
}

/// Advisory RTT for the wire: transport-smoothed f64 milliseconds, rounded
/// and saturated into the u32 (the tag-97 `round_rtt` shape, verbatim).
fn round_rtt(ms: f64) -> u32 {
    ms.round().clamp(0.0, u32::MAX as f64) as u32
}

/// The `path_report` log value for a [`PathKind`] — lowercase, the parsing
/// contract for the live-run harnesses (exhaustive: a new kind extends this
/// or fails to compile, never logs a guess). `pub` since gortyn/2.1: the
/// `ssh.stream_closed` flow-audit payload carries the SAME vocabulary, and
/// two mappings would drift.
pub fn path_kind_str(kind: proxenos_ipc::PathKind) -> &'static str {
    use proxenos_ipc::PathKind;
    match kind {
        PathKind::Direct => "direct",
        PathKind::Relay => "relay",
        PathKind::Mixed => "mixed",
        PathKind::Unknown => "unknown",
    }
}

pub(crate) use proxenos_types::hex;

/// The relay-ceiling clause's predicate, for one connection: its SELECTED
/// path transits a relay outside the effective set. See `sweep()`.
fn relay_deauthorized(c: &SupervisedConn, ceiling: &RelayCeiling) -> bool {
    ceiling.excludes(&c.conn.path())
}

/// The agent key-coverage clause's verdict, for one connection: `None`
/// spares it; otherwise the input it closes with — `Revoked` for a
/// requester whose cert has lapsed (membership, not grant omission; F-15),
/// `GrantRevoked` for every other coverage loss — and `Revoked` too when
/// this seat (`local`) is itself not a member of `set` at `now` (its cert
/// lapsed, or the set no longer binds it: a membership loss on this side).
/// That term is derived here, from the set and the instant the handler is
/// given, so no caller can judge it at another instant or from another set.
/// The label is all it changes: whether the connection closes is the
/// handler's answer alone. See `sweep()`.
fn agent_coverage_close(
    h: &Served<dyn crate::ssh_agent::SshAgentHandler>,
    peer: MeshId,
    c: &SupervisedConn,
    set: &AuthorizedSet,
    now: u64,
    local: MeshId,
) -> Option<Input> {
    let lost = c.kind == ConnKind::SshAgent
        && c.direction == Direction::TheyDialed
        && c.served_keys
            .iter()
            .any(|k| !h.retains_key(peer, set, k, now));
    if !lost {
        return None;
    }
    // The handler judged at this same `now`, so its answer and this label
    // cannot straddle the expiry second. Inclusive of the instant, as
    // `verify_cert` and the handler's resolution both read it. `None`
    // (unbound) is not an expiry.
    let lapsed = set
        .sole_device_uuid_of(&peer)
        .and_then(|uuid| set.not_after_of(uuid))
        .is_some_and(|not_after| not_after < now);
    let own = !set.contains_at(&local, now);
    Some(if lapsed || own {
        Input::Revoked
    } else {
        Input::GrantRevoked
    })
}

/// See [`SupervisorCore::lapse_reported`].
#[derive(Debug, Default)]
pub(crate) struct LapseReported {
    members: HashSet<MeshId>,
    every_other: bool,
    own: bool,
}

/// The ERROR a seat logs once every other member's cert has lapsed. It names
/// the one remedy that still reaches the seat: with every peer refused at the
/// handshake, no snapshot arrives over the mesh, so the new one installs from
/// the snapshot file (`tools/fleet/test-mesh.md`, "Install without a
/// restart").
const EVERY_OTHER_MEMBER_LAPSED: &str = "every other member's certificate has expired: this seat \
    can reach no peer, and no snapshot can reach it over the mesh; re-run the ceremony and copy \
    the new snapshot file onto each seat";

/// The ERROR a seat logs once its OWN cert has lapsed: every peer refuses it
/// at the handshake, so, as when every other member has lapsed, no snapshot
/// arrives over the mesh and the new one installs from the snapshot file on
/// this seat (`tools/fleet/test-mesh.md`, "Install without a restart").
const OWN_CERT_LAPSED: &str = "this seat's own certificate has expired: every peer refuses it, \
    and no snapshot can reach it over the mesh; re-run the ceremony and copy the new snapshot \
    file onto this seat";

/// One lapsed member: its id, and its sole device uuid and expiry when known.
type Lapse = (MeshId, Option<String>, Option<u64>);

/// The members of `set` whose cert has lapsed at `now` (in the set, not a
/// member at `now`), each with its device uuid and expiry when
/// `sole_device_uuid_of` names one (a set this crate builds always does: a
/// snapshot binding one endpoint under two uuids is refused whole), never a
/// blank uuid or an expiry of zero; whether every member OTHER than `local`
/// has lapsed (false when there is no other member); and whether `local`
/// itself has.
fn lapsed_members(set: &AuthorizedSet, local: MeshId, now: u64) -> (Vec<Lapse>, bool, bool) {
    let mut lapsed = Vec::new();
    let (mut others, mut others_lapsed, mut own_lapsed) = (0usize, 0usize, false);
    for id in set.member_ids() {
        let gone = !set.contains_at(id, now);
        if *id == local {
            own_lapsed = gone;
        } else {
            others += 1;
            others_lapsed += usize::from(gone);
        }
        if gone {
            let uuid = set.sole_device_uuid_of(id).map(str::to_owned);
            let not_after = uuid.as_deref().and_then(|u| set.not_after_of(u));
            lapsed.push((*id, uuid, not_after));
        }
    }
    lapsed.sort_unstable_by_key(|(id, _, _)| *id);
    (lapsed, others > 0 && others == others_lapsed, own_lapsed)
}

pub(crate) fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The daemon-facing supervisor: [`start`](Self::start) is the synchronous
/// startup gate (key custody, pinned root, bind — hard failures fail proxd
/// startup), [`run`](Self::run) is the long-running loop the daemon spawns
/// onto its task `JoinSet`.
pub struct MeshSupervisor {
    core: SupervisorCore,
    rx: mpsc::Receiver<Event>,
    /// Drained by run()'s ONE ordered relay-op executor (byzantion/5.3).
    relay_ops_rx: mpsc::UnboundedReceiver<RelayOp>,
    snapshot_path: PathBuf,
    poll_interval: Duration,
    local_id: MeshId,
    /// Configured coordinators — one client task each (spawned by `run`).
    coordinators: Vec<CoordinatorPeer>,
    /// The start-time judgment of the cached relay voucher (R4b).
    voucher_judgment: crate::endpoint::VoucherJudgment,
}

impl MeshSupervisor {
    /// Bring the mesh endpoint up:
    ///
    /// 1. load/create the transport key (0600 custody — see `keyfile`);
    /// 2. read the pinned root public key (REQUIRED), and keep the cached
    ///    relay voucher only if it names that root;
    /// 3. attempt the initial snapshot install, of the newest list the root
    ///    signed in `snapshot_path` and the seat's kept file (`BootLists`) —
    ///    BEFORE bind since
    ///    byzantion/5.3, so the bind posture derives from the installed
    ///    ceiling (no usable list in either = the deny-all empty-set boot
    ///    posture — logged, NOT fatal; the poll loop keeps watching);
    /// 4. build the relay posture: installed ⇒ the effective ceiling
    ///    (authorized ∩ selected; empty ⇒ `Disabled` — the signed LAN-only
    ///    posture) with config `relay_urls` IGNORED (out-of-ceiling entries
    ///    dropped loudly); epoch 0 ⇒ config `relay_urls` (the bootstrap
    ///    window — `RelayMode::Custom` via `RelayMap`, or `Disabled` when
    ///    none; never the n0 default);
    /// 5. bind the endpoint on [`PRESENCE_ALPN`] plus each service ALPN whose
    ///    handler is configured (stoa, inference, coord, ssh — fail-closed;
    ///    [`SSH_ALPN`] is offered iff `[mesh].serve_ssh` resolved an
    ///    [`crate::ssh::SshHandler`]), with the
    ///    [`AdmissionHook`](proxenos_ipc::AdmissionHook) over the ONE shared
    ///    set, and schedule the initial static-peer dials;
    /// 6. emit `mesh_started{policy, epoch, members, endpoint_id}` — the
    ///    startup line that names the resolved policy.
    pub async fn start(mut cfg: MeshConfig) -> Result<Self, MeshStartError> {
        let key = load_or_create_transport_key(&cfg.transport_key_path)?;
        let endpoint_id = key.endpoint_id();
        // byzantion/3.1: custody is enforced from birth (a present-but-open
        // or malformed keyfile fails startup like the transport key), but the
        // key itself is optional — the phase-3 rider's startup posture.
        let capability_key = load_capability_key(&cfg.capability_key_path)?;
        match &capability_key {
            Some(cap) => tracing::info!(
                target: "mesh",
                capability_pub = %hex(&cap.public_bytes()),
                // The seat-side half of the key-binding comparison (gortyn/1.1):
                // words over the LIVE (endpoint_id, capability_pub) pair, for
                // the operator to match against the phone's key-change row
                // before approving. A procedure, not a control.
                key_binding_words = %proxenos_mesh_cert::key_binding_confirmation_words(
                    &endpoint_id,
                    &cap.public_bytes(),
                ),
                "capability key loaded"
            ),
            None => tracing::info!(
                target: "mesh",
                path = %cfg.capability_key_path.display(),
                "no capability key; outbound mesh calls that need one will refuse \
                 until one is provisioned or made by `proxd identity` and \
                 certified at a ceremony"
            ),
        }
        // Astra review A8-02: on Windows the root, and the directory holding
        // it, are judged on the handle the bytes come from; nothing else pins
        // the root, so a replaced one would be the anchor every snapshot and
        // grant set verifies against. Off Windows, `std::fs::read`.
        // #676 round 1: through the boot reader, like the snapshot below, so a
        // courier's copy holding the root open is retried before it refuses.
        let root_pub = proxenos_ipc::read_trusted_file_and_dir_at_boot(&cfg.root_pub_path)
            .await
            .map_err(|e| MeshStartError::RootPub {
                path: cfg.root_pub_path.display().to_string(),
                source: e,
            })?;
        // R4b (`docs/future/0215`): the cached voucher rides the first bind
        // only if it names THIS root. After a root switch that kept the
        // endpoint key, the old root's voucher is still genuine, and the relay
        // seats a connection in the slot of the VOUCHER's root, where the seat
        // is still a member under the same key (R4's rehearsal step 8a; the
        // agora twin's `a_root_switch_never_presents_the_old_roots_cached_voucher`),
        // while this seat's coordinator fetch resolves the slot of the PINNED
        // root. Judged ONCE, from the token taken once, against the bytes just
        // read, which ARE the fetch's authority claim and the install gate's
        // anchor; this judgment logs the ONE WARN, so every embedder sees why a
        // credential was withheld, before the bind. The daemon acts on it
        // (`voucher_judgment`) and never judges again. A dropped token is
        // simply no credential: the managed relay denies, and H7 plus the
        // daemon's refresh bring this root's voucher.
        let cached_token = cfg
            .relay_auth_token
            .take()
            .map(|token| token.trim().to_owned());
        let verdict = crate::endpoint::CachedVoucher::of(cached_token.as_deref(), &root_pub);
        let (relay_auth_token, judged_token) = match verdict {
            crate::endpoint::CachedVoucher::Kept => (cached_token, None),
            crate::endpoint::CachedVoucher::Absent => (None, None),
            crate::endpoint::CachedVoucher::OtherRoot
            | crate::endpoint::CachedVoucher::Undecodable => {
                tracing::warn!(
                    target: "mesh",
                    reason = if verdict == crate::endpoint::CachedVoucher::OtherRoot {
                        "it names another mesh root"
                    } else {
                        "it does not decode"
                    },
                    "the cached relay voucher is not presented at the first bind"
                );
                (None, cached_token)
            }
        };
        let voucher_judgment = crate::endpoint::VoucherJudgment {
            root_pub_sec1: root_pub.clone(),
            verdict,
            judged_token,
        };
        if cfg.policy == VerifierPolicy::AllowDevSoftware {
            tracing::warn!(
                target: "mesh",
                "mesh verifier policy is allow-dev-software: software-custody issuer \
                 chains are accepted (a dev/evidence posture, never production)"
            );
        }
        // Caller-supplied when the daemon wants to read the live set from
        // outside this crate (gortyn/1.1); its own otherwise. Either way the
        // install gate below is the one writer, and it starts from whatever
        // this holds — an injected handle is expected to be `default()` at
        // startup, and a non-default one would simply be the state the boot
        // install compares against.
        let authorized = cfg
            .authorized
            .take()
            .unwrap_or_else(|| Arc::new(RwLock::new(AuthorizedSet::default())));
        let installed = Arc::new(RwLock::new(InstalledSnapshot::default()));
        let ceiling = Arc::new(RwLock::new(RelayCeiling {
            epoch: 0,
            effective: vec![],
            bootstrap_self: cfg.relay_urls.first().cloned(),
        }));

        // The boot install runs BEFORE bind (byzantion/5.3): the bind
        // posture derives from the installed ceiling, so the ONE gate must
        // see the snapshot file first — over the same shared Arcs the core
        // takes below. The boot `snapshot_installed{source=file}` fires
        // exactly once: the core remembers these bytes and the first tick's
        // re-read dedups. Only an ABSENT file is no snapshot yet (Astra
        // pre-check): a file that is there but cannot be read — refused
        // custody (Windows, Astra review A8-02), an absent one beside a
        // directory out of custody, a failed read, one another process still
        // holds after the bounded retry (Astra delta) — refuses the start,
        // like the root above.
        let boot_bytes =
            match proxenos_ipc::read_trusted_file_and_dir_at_boot(&cfg.snapshot_path).await {
                Ok(bytes) => Some(bytes),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => {
                    return Err(MeshStartError::Snapshot {
                        path: cfg.snapshot_path.display().to_string(),
                        source: e,
                    });
                }
            };
        // The seat's own kept list, on the snapshot's terms: only an absent
        // file is none.
        let kept_list = cfg.kept_list.take();
        let kept_bytes = match &kept_list {
            None => None,
            Some(kept) => match proxenos_ipc::read_trusted_file_and_dir_at_boot(&kept.path).await {
                Ok(bytes) => Some(bytes),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => {
                    return Err(MeshStartError::KeptList {
                        path: kept.path.display().to_string(),
                        snapshot_path: cfg.snapshot_path.display().to_string(),
                        source: e,
                    });
                }
            },
        };
        let (kept_path, keep_installs) = kept_list.map(|kept| (kept.path, kept.installs)).unzip();
        // Shared with the core below so a corrupt snapshot file cannot
        // double-report across the boot/first-tick seam (R27).
        let rejection_throttle = Mutex::new(RejectionThrottle::default());
        let lists = BootLists::choose(boot_bytes.as_deref(), kept_bytes.as_deref(), &root_pub);
        let snapshot_floor = lists.newest.map_or(0, |(.., epoch)| epoch);
        let offer = |bytes: &[u8], source: SnapshotSource| {
            install_snapshot(
                InstallGate {
                    authorized: &authorized,
                    installed: &installed,
                    ceiling: &ceiling,
                    relay_selection: cfg.relay_selection.as_deref(),
                    root_pub: &root_pub,
                    policy: cfg.policy,
                    events: cfg.events.as_ref(),
                    throttle: &rejection_throttle,
                    // An offer never touches the latch; the core owns the
                    // real one.
                    reevaluate_refused: &Mutex::new(None),
                    floor: snapshot_floor,
                    keep: keep_installs
                        .as_ref()
                        .filter(|_| source == SnapshotSource::File && lists.keep_file_install),
                },
                Intake::Offer { bytes, source },
                now_unix(),
            )
        };
        for (bytes, source) in &lists.unsigned {
            offer(bytes, *source);
            if let (SnapshotSource::Kept, Some(kept)) = (source, &kept_path) {
                // Another root's is replaced by the next list that installs.
                let way_out = if lists.keep_file_install {
                    String::new()
                } else {
                    format!(
                        ". A newer list from the mesh replaces it. To replace it by hand, stop \
                         proxd, put the newest signed member list at {} and delete the kept file",
                        cfg.snapshot_path.display()
                    )
                };
                tracing::warn!(
                    target: "mesh",
                    "the member list this machine kept is not signed by its mesh root and is \
                     ignored: {}; the list in use may be older than the one it had{way_out}",
                    kept.display()
                );
            }
        }
        if let Some((bytes, source, number)) = lists.newest {
            let snapshot_path = cfg.snapshot_path.display();
            match lists.passed_over {
                Some(older) if older < number => tracing::info!(
                    target: "mesh",
                    "the kept member list (number {number}) is newer than {snapshot_path} \
                     (number {older}) and is used"
                ),
                // Two different lists the root signed with one number: only a
                // newer one says which of them it meant.
                Some(_) => tracing::warn!(
                    target: "mesh",
                    "{snapshot_path} holds another member list with the same number ({number}) \
                     as the kept one; the kept one is used. Sign a newer list to settle it"
                ),
                None => {}
            }
            // Refused by the clock or by a binding, not by the root: an older
            // list would bring back what this one removed, so none is offered.
            if let InstallDisposition::Invalid { reason } = offer(bytes, source) {
                tracing::warn!(
                    target: "mesh",
                    "the newest member list (number {number}) was refused: {reason}. This \
                     machine starts with no members and does not use an older list. Put a newer \
                     signed member list at {snapshot_path}"
                );
            }
        }

        // The bind posture (byzantion/5.3): installed ⇒ the effective set,
        // config `relay_urls` IGNORED (out-of-ceiling entries dropped
        // loudly); epoch 0 ⇒ config `relay_urls` — the bootstrap window.
        let bind_relays: Vec<String> = {
            let c = ceiling.read().unwrap_or_else(PoisonError::into_inner);
            if c.active() {
                for url in &cfg.relay_urls {
                    if !c.permits(url) {
                        tracing::warn!(target: "mesh", url = %url, "relay_dropped");
                    }
                }
                c.effective.iter().map(|r| r.raw.clone()).collect()
            } else {
                cfg.relay_urls.clone()
            }
        };

        // The embedded coordinator's serving state (byzantion/5.4, ADR
        // 0020): constructed HERE, over the Arcs the supervisor already
        // owns, AFTER the boot install (the notify watch seeds from the
        // installed epoch) — no injection parameter exists through which
        // the daemon could hand the serving path a store or audit handle.
        let coord = cfg.serve_coordinator.then(|| {
            Arc::new(CoordServerState::new(
                root_pub.clone(),
                authorized.clone(),
                installed.clone(),
            ))
        });

        // Fail-closed stoa binding (byzantion/3.2): the ALPN is offered iff a
        // handler is configured — no handler, no stoa surface at all. The
        // inference ALPN (byzantion/4.3) and the coord ALPN (byzantion/5.4)
        // bind by the same rule.
        let mut alpns = vec![PRESENCE_ALPN.to_vec()];
        if cfg.stoa_handler.is_some() {
            alpns.push(STOA_ALPN.to_vec());
        }
        if cfg.inference_handler.is_some() {
            alpns.push(INFERENCE_ALPN.to_vec());
        }
        if coord.is_some() {
            alpns.push(COORD_ALPN.to_vec());
        }
        if cfg.ssh_handler.is_some() {
            alpns.push(SSH_ALPN.to_vec());
        }
        if cfg.ssh_agent_handler.is_some() {
            alpns.push(SSH_AGENT_ALPN.to_vec());
        }

        // The self-published directory services (byzantion/2.1 →
        // byzantion/5.4): `presence` always; `stoa` iff the handler is
        // configured (advisory reachability only, never authorization);
        // `inference` iff configured AND the stoa handler exists (the flag
        // names an op served over stoa — publishing it handler-less would be
        // an honest-signal violation, byzantion/4.2); `coord` iff this seat
        // serves the embedded coordinator (published AND consumed — derived
        // coordinator polling). The `ssh` and `agent` tenants publish
        // nothing (`a_seat_serving_the_agent_tenant_publishes_no_agent_service`).
        let mut services = vec![crate::PRESENCE_SERVICE.to_string()];
        if cfg.stoa_handler.is_some() {
            services.push(crate::STOA_SERVICE.to_string());
            if cfg.advertise_inference {
                services.push(crate::INFERENCE_SERVICE.to_string());
            }
        }
        if coord.is_some() {
            services.push(crate::COORD_SERVICE.to_string());
        }
        let (transport, registrar) = crate::endpoint::bind_endpoint(
            &key,
            alpns,
            &bind_relays,
            authorized.clone(),
            cfg.loopback_only,
            cfg.lan_discovery,
            // byzantion/10.5a: the cached voucher rides the FIRST bind, so
            // a restart does not spend a managed-relay deny waiting for
            // the refresh task's first pass — once screened to this root
            // (R4b, above).
            crate::endpoint::RelayAuth {
                token: relay_auth_token.as_deref(),
                managed_suffixes: &cfg.managed_relay_suffixes,
            },
        )
        .await?;
        let transport = Arc::new(transport);
        // Bound `Disabled`, iroh constructs no relay transport — the 0→n
        // ceiling growth stages until rebind (the recorded floor).
        let relay_transport_bound = !bind_relays.is_empty();
        // The reconcile's diff base: what the bind just put in the live map
        // (bind_endpoint already hard-validated these URLs).
        let relay_map_belief: Vec<RelayUrl> =
            bind_relays.iter().filter_map(|u| u.parse().ok()).collect();
        let (tx, rx) = mpsc::channel(1024);
        let (relay_ops, relay_ops_rx) = mpsc::unbounded_channel();
        let mut core = SupervisorCore {
            transport,
            registrar,
            authorized,
            root_pub,
            policy: cfg.policy,
            keepalive: cfg.keepalive,
            static_peers: cfg.static_peers,
            local_id: endpoint_id,
            directory: BTreeMap::new(),
            installed,
            ceiling,
            relay_selection: cfg.relay_selection,
            relay_ops,
            relay_transport_bound,
            relay_map_belief,
            relay_auth: relay_auth_token.clone(),
            relay_auth_bound: relay_auth_token,
            last_rebind_at: 0,
            managed_suffixes: cfg.managed_relay_suffixes,
            relay_health: HashMap::new(),
            forced_refresh_at: HashMap::new(),
            entitlement_refresh: cfg.entitlement_refresh,
            stripped_hint_warned: HashSet::new(),
            rejection_throttle,
            events: cfg.events,
            stoa_handler: cfg.stoa_handler.map(Served::new),
            inference_handler: cfg.inference_handler.map(Served::new),
            ssh_handler: cfg.ssh_handler.map(Served::new),
            ssh_agent_handler: cfg.ssh_agent_handler.map(Served::new),
            agent_slots: HashMap::new(),
            inference_rooms: Default::default(),
            agent_dial_flights: AgentDialFlights::default(),
            coord,
            coord_clients: HashMap::new(),
            static_coordinator_ids: cfg.coordinators.iter().map(|c| c.id).collect(),
            lapse_reported: LapseReported::default(),
            services,
            poll_interval: cfg.poll_interval,
            coord_shutdown: None,
            capability_key,
            capability_key_path: cfg.capability_key_path,
            registry: HashMap::new(),
            last_presence: HashMap::new(),
            coordinator_sessions: HashSet::new(),
            redial: HashMap::new(),
            // The boot install already consumed these bytes (remembered
            // verdict-independently, exactly as on_tick records them) — the
            // first tick dedups instead of re-installing.
            // The FILE's bytes, whichever list was installed: an older
            // `snapshot_path` the start passed over is not offered at a tick.
            last_snapshot_bytes: boot_bytes.clone(),
            reevaluate_refused: Mutex::new(None),
            snapshot_floor,
            keep_installs,
            next_conn_id: 1,
            tx,
            tasks: JoinSet::new(),
            #[cfg(test)]
            tap: None,
            #[cfg(test)]
            serving_started: Arc::default(),
        };
        // A serving seat seeds its OWN NodeAddr into the serving directory
        // (byzantion/5.4 — about-self trivially true; advisory). The boot
        // install ran before the state existed, so this is the boot-epoch
        // seed; every later install re-seeds via `try_install` (which also
        // heals the deny-all-boot case once a snapshot admits this seat).
        core.seed_own_directory_entry();
        // The immediate-first-tick idiom, run synchronously so the initial
        // static-peer dials are already scheduled when the loop starts (the
        // install itself happened pre-bind; this tick dedups it).
        core.on_tick(boot_bytes, now_unix());
        let (epoch, members) = {
            let set = core
                .authorized
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            (set.epoch(), set.len())
        };
        tracing::info!(
            target: "mesh",
            policy = ?cfg.policy,
            epoch,
            members,
            endpoint_id = %hex(&endpoint_id),
            "mesh_started"
        );
        Ok(Self {
            core,
            rx,
            relay_ops_rx,
            snapshot_path: cfg.snapshot_path,
            poll_interval: cfg.poll_interval,
            local_id: endpoint_id,
            coordinators: cfg.coordinators,
            voucher_judgment,
        })
    }

    /// The seat's capability signing key, when provisioned — held by the
    /// supervisor core (the byzantion/3.2 outbound mint runs INSIDE the
    /// loop; the key never leaves it); `None` is the outbound-refusal
    /// posture (the phase-3 rider: the arm errors loudly naming the
    /// keyfile).
    pub fn capability_key(&self) -> Option<&CapabilityKey> {
        self.core.capability_key.as_ref()
    }

    /// The outbound stoa handle (byzantion/3.2): a clonable sender into the
    /// supervisor loop, obtained between [`start`](Self::start) and
    /// [`run`](Self::run) — the daemon wires it into its dispatch seam.
    /// Calls refuse cleanly once the loop stops.
    pub fn stoa_client(&self) -> crate::stoa::StoaClient {
        crate::stoa::StoaClient {
            tx: self.core.tx.clone(),
        }
    }

    /// The peer-status handle (byzantion/4.2): the fleet puller's window
    /// into presence/RTT/directory state, obtained like
    /// [`stoa_client`](Self::stoa_client) — loop-owned data leaves only as
    /// point-in-time [`PeerStatus`] snapshots.
    pub fn peer_status_client(&self) -> PeerStatusClient {
        PeerStatusClient {
            tx: self.core.tx.clone(),
        }
    }

    /// The mesh-status handle (byzantion/6.1, ADR 0021): the tag-98 read's
    /// window into the seat's own mesh state, obtained like
    /// [`stoa_client`](Self::stoa_client) — loop-owned data leaves only as a
    /// point-in-time report.
    pub fn mesh_status_client(&self) -> MeshStatusClient {
        MeshStatusClient {
            tx: self.core.tx.clone(),
        }
    }

    /// The start-time judgment of the cached relay voucher (R4b,
    /// `docs/future/0215`): the verdict, the token it judged when that token
    /// was withheld, and the pinned root it was judged against — ONE value,
    /// so the daemon's refresh (which fetches for this root and settles the
    /// cache file from this verdict) cannot mix two supervisors' answers.
    pub fn voucher_judgment(&self) -> crate::endpoint::VoucherJudgment {
        self.voucher_judgment.clone()
    }

    /// The pinned root (SEC1) `start` read in custody and anchored the
    /// install gate on (#676 round 1): the daemon's ONE copy of it. Every
    /// other verifier, the grant-set installer first, takes these bytes, so
    /// no second read can disagree with the supervisor's or fail where it
    /// passed.
    pub fn root_pub_sec1(&self) -> Vec<u8> {
        self.core.root_pub.clone()
    }

    /// The relay-credential handle (byzantion/10.5a): the daemon's voucher
    /// refresh task installs each freshly fetched token through it, obtained
    /// like [`mesh_status_client`](Self::mesh_status_client).
    pub fn relay_auth_client(&self) -> RelayAuthClient {
        RelayAuthClient {
            tx: self.core.tx.clone(),
        }
    }

    /// The host-resume handle (owed/release-readiness/t13/12): proxd's suspend
    /// detector reports each wake through it, obtained like
    /// [`grant_sweep_client`](Self::grant_sweep_client).
    pub fn host_resume_client(&self) -> HostResumeClient {
        HostResumeClient {
            tx: self.core.tx.clone(),
        }
    }

    /// The grant-sweep wake handle (gortyn/1.1 Chunk D): the daemon's
    /// grant-set install gate fires it on every strictly-newer install,
    /// obtained like [`relay_auth_client`](Self::relay_auth_client).
    pub fn grant_sweep_client(&self) -> GrantSweepClient {
        GrantSweepClient {
            tx: self.core.tx.clone(),
        }
    }

    /// The outbound inference handle (byzantion/4.3): the daemon's mesh
    /// dialer wires it into the endpoint's divert seam, obtained like
    /// [`stoa_client`](Self::stoa_client). The loop owns the mint and the
    /// dial; the byte pump runs on the caller's task.
    pub fn inference_client(&self) -> crate::inference::InferenceClient {
        crate::inference::InferenceClient {
            tx: self.core.tx.clone(),
        }
    }

    /// The daemon-facing outbound agent handle (gortyn/4.1 — the
    /// [`ssh_client`](Self::ssh_client) pattern), obtained between `start`
    /// and `run`. Available on every seat, handler or not: dialing needs no
    /// local handler (authority lives at the key-holding seat), which is the
    /// inference/ssh `WeDialed` exemption's third instance.
    pub fn agent_client(&self) -> crate::ssh_agent::AgentClient {
        crate::ssh_agent::AgentClient {
            tx: self.core.tx.clone(),
        }
    }

    /// The outbound ssh handle (gortyn/2.1 P2-2): the daemon's `SshDialer`
    /// seam wires it into the kernel's OnceLock, obtained like
    /// [`stoa_client`](Self::stoa_client). The loop owns membership + address
    /// resolution and the dial (NO mint — admission authority is the
    /// target's); the byte pump runs on the caller's task.
    pub fn ssh_client(&self) -> crate::ssh::SshClient {
        crate::ssh::SshClient {
            tx: self.core.tx.clone(),
        }
    }

    /// This endpoint's mesh identity (the loggable half of the key).
    pub fn local_id(&self) -> MeshId {
        self.local_id
    }

    /// The locally bound socket addresses (dial hints for same-host/LAN
    /// peers — the hermetic tests' wiring).
    pub fn bound_sockets(&self) -> Vec<SocketAddr> {
        self.core.transport.bound_sockets()
    }

    /// The supervisor loop. Runs until `shutdown` cancels, then closes every
    /// supervised connection `(0, b"shutdown")`, drains its leaf tasks and
    /// closes the endpoint (`close_by`).
    pub async fn run(self, shutdown: CancellationToken) {
        let MeshSupervisor {
            mut core,
            mut rx,
            mut relay_ops_rx,
            snapshot_path,
            poll_interval,
            local_id,
            coordinators,
            voucher_judgment: _,
        } = self;

        // The ordered relay-op executor (byzantion/5.3): ONE task drains the
        // reconcile's queue so live map updates apply in install order —
        // interleaved per-op spawns could reorder an add/remove pair across
        // installs.
        {
            let transport = core.transport.clone();
            let events = core.tx.clone();
            let token = shutdown.clone();
            core.tasks.spawn(async move {
                loop {
                    tokio::select! {
                        biased;
                        _ = token.cancelled() => break,
                        op = relay_ops_rx.recv() => match op {
                            Some(RelayOp::Insert { url, auth_token }) => {
                                transport.insert_relay(url, auth_token.as_deref()).await;
                            }
                            Some(RelayOp::Remove(url)) => {
                                transport.remove_relay(&url).await;
                            }
                            Some(RelayOp::Rebind { urls, token, suffixes }) => {
                                // byzantion/10.5a as-built: the voucher-refresh
                                // rebind. The op carries the complete posture;
                                // completion reports back so the loop's
                                // `relay_auth_bound` moves only on success.
                                let auth = crate::endpoint::RelayAuth {
                                    token: token.as_deref(),
                                    managed_suffixes: &suffixes,
                                };
                                let ok = match crate::endpoint::relay_mode(&urls, auth) {
                                    Ok(mode) => match transport.rebind(mode).await {
                                        Ok(()) => true,
                                        Err(e) => {
                                            tracing::warn!(
                                                target: "mesh",
                                                error = %e,
                                                "endpoint rebind failed; the old \
                                                 endpoint stays live"
                                            );
                                            false
                                        }
                                    },
                                    Err(e) => {
                                        tracing::warn!(
                                            target: "mesh",
                                            error = %e,
                                            "rebind posture did not compose; skipped"
                                        );
                                        false
                                    }
                                };
                                let relay_bound = !urls.is_empty();
                                let _ = events
                                    .send(Event::RelayRebound { token, relay_bound, ok })
                                    .await;
                            }
                            None => break,
                        }
                    }
                }
            });
        }

        // Derived coordinator clients (byzantion/5.4) spawn from the tick
        // reconcile under children of this token; unset = the reconcile
        // spawns nothing (the deterministic-test posture).
        core.coord_shutdown = Some(shutdown.clone());

        // One coordinator client per [[mesh.coordinators]] entry
        // (byzantion/2.1): dial-side only, feeding the ONE install gate via
        // Event::CoordinatorSnapshot; NOT supervised presence connections
        // (no keepalive/presence machine — coordinator liveness is fetch
        // success, and register()'s ALPN routing never sees them). The
        // static list is bootstrap + manual override since byzantion/5.4 —
        // derived clients (membership ∩ directory-`coord`) reconcile on the
        // tick, and a static entry always wins its derived twin. The
        // self-published services vec is composed in `start()`
        // (`core.services`).
        for target in coordinators {
            core.tasks.spawn(crate::coordinator::client(
                core.transport.clone(),
                target,
                core.root_pub.clone(),
                crate::coord::NodeAddr {
                    endpoint_id: local_id.to_vec(),
                    services: core.services.clone(),
                    // Stamped per publish from the live ceiling
                    // (byzantion/5.3), like published_at_unix.
                    relay_url: None,
                    published_at_unix: 0, // stamped per publish
                },
                core.installed.clone(),
                core.authorized.clone(),
                core.ceiling.clone(),
                poll_interval,
                core.tx.clone(),
                shutdown.clone(),
            ));
        }

        // The accept loop: every admitted inbound connection funnels to the
        // ONE registration point via Event::Accepted.
        {
            let transport = core.transport.clone();
            let tx = core.tx.clone();
            let token = shutdown.clone();
            core.tasks.spawn(async move {
                loop {
                    tokio::select! {
                        biased;
                        _ = token.cancelled() => break,
                        res = transport.accept() => match res {
                            Ok(conn) => {
                                if tx.send(Event::Accepted(conn)).await.is_err() {
                                    break;
                                }
                            }
                            // accept() only errs when the endpoint closed.
                            Err(_) => break,
                        }
                    }
                }
            });
        }

        let mut ticker = tokio::time::interval(poll_interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // Astra review A8-02: a snapshot file that fails custody (Windows)
        // gives the tick no bytes, as an absent or unreadable one does, so the
        // installed set stays; the WARN fires once per refused file.
        let mut refusals = proxenos_ipc::RefusalLatch::default();
        loop {
            // Reap finished leaf tasks (non-blocking; events and ticks drive
            // the loop often enough that completion never accumulates).
            while let Some(res) = core.tasks.try_join_next() {
                if let Err(e) = res
                    && e.is_panic()
                {
                    tracing::warn!(target: "mesh", error = %e, "mesh task panicked");
                }
            }
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => break,
                _ = ticker.tick() => {
                    let path = snapshot_path.clone();
                    // The read and, when it failed, the file's stamp: both
                    // blocking, both off the async thread.
                    let (read, stamp) = tokio::task::spawn_blocking(move || {
                        let read = proxenos_ipc::read_trusted_file_and_dir(&path);
                        let stamp = read
                            .as_ref()
                            .err()
                            .filter(|e| proxenos_ipc::custody_refusal(e).is_some())
                            .and_then(|_| proxenos_ipc::file_stamp(&path));
                        (read, stamp)
                    })
                    .await
                    .unwrap_or_else(|e| (Err(std::io::Error::other(e)), None));
                    let (bytes, refused) = refusals.judge(read, stamp);
                    if let Some(refusal) = refused {
                        tracing::warn!(
                            target: "mesh",
                            snapshot = %snapshot_path.display(),
                            "snapshot file not installed: {refusal} The installed snapshot, if \
                             any, stays; this file installs only once it is fixed"
                        );
                    }
                    core.on_tick(bytes, now_unix());
                }
                ev = rx.recv() => match ev {
                    Some(ev) => core.on_event(ev),
                    // Unreachable while core holds a tx clone; treat as stop.
                    None => break,
                },
            }
        }

        core.shutdown();
        rx.close();
        // The closed connections unblock the per-conn tasks; abort stragglers
        // (parked dial backoffs) after a short grace (the daemon JoinSet
        // drain pattern).
        let drain_ends = tokio::time::Instant::now() + STOP_DRAIN_BOUND;
        let drained = tokio::time::timeout_at(drain_ends, async {
            while core.tasks.join_next().await.is_some() {}
        })
        .await;
        if drained.is_err() {
            core.tasks.abort_all();
            while core.tasks.join_next().await.is_some() {}
        }
        // Closed, not left to drop: a dropped endpoint is aborted, and the
        // closes queued above can be lost with it (owed t9/109).
        close_by(drain_ends, core.transport.close()).await;
        tracing::debug!(target: "mesh", "mesh supervisor stopped");
    }
}

// The hermetic supervisor matrix: real iroh endpoint pairs over `bind_local`
// (loopback, RelayMode::Disabled, explicit hints — no discovery, no n0
// contact; the H1 test's localhost pattern), plus the DETERMINISTIC
// sweep-race test driven through the core's synchronous step methods with a
// stubbed connection (no timers, no run loop). ms-scale knobs with generous
// timeout multipliers — the known flaky-under-full-suite-load precedent:
// re-run, don't debug, if a timeout fires under load.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::coord_server::CoordServerState;
    use crate::{CLOSE_REVOKED, load_or_create_transport_key};
    use proxenos_ipc::{AdmissionHook, MeshStream, PathMetrics, PlainMeshStream};
    use proxenos_mesh_cert::{CertPayload, MeshRoot};
    use std::path::Path;

    /// Generous outer bound for every await (the ~20x multiplier discipline).
    const PATIENCE: Duration = Duration::from_secs(15);

    fn random_secret() -> iroh::SecretKey {
        let mut seed = [0u8; 32];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut seed);
        iroh::SecretKey::from_bytes(&seed)
    }

    /// `backoff_delay`'s values: attempt 0 is immediate; attempt n waits a base
    /// of min(2^(n-1), 60) s plus up to 25% of it as jitter, so the base caps
    /// at 60 s from attempt 7 on and a wait reaches 75 s. The jitter is random,
    /// so each attempt is sampled many times; every sample must fall in its
    /// band. It pins the function's values, not that a caller uses them:
    /// presence and the coordinator client back off through it after a failed
    /// dial, which is how they pace redials to a seat that leaves their dial
    /// unanswered (owed release-readiness/t8/11).
    #[test]
    fn backoff_delay_doubles_from_one_second_to_a_jittered_sixty_second_cap() {
        assert_eq!(backoff_delay(0), Duration::ZERO, "attempt 0 dials at once");
        for (attempt, base_secs) in [
            (1, 1),
            (2, 2),
            (3, 4),
            (4, 8),
            (5, 16),
            (6, 32),
            (7, 60),
            (8, 60),
            (100, 60),
            (u32::MAX, 60),
        ] {
            let floor = Duration::from_secs(base_secs);
            let ceiling = Duration::from_millis(base_secs * 1_250);
            for _ in 0..200 {
                let delay = backoff_delay(attempt);
                assert!(
                    (floor..=ceiling).contains(&delay),
                    "attempt {attempt}: {delay:?} outside [{floor:?}, {ceiling:?}]"
                );
            }
        }
    }

    /// A handler as `start` hands it to the core.
    fn serve<H: ?Sized>(handler: Arc<H>) -> Option<Served<H>> {
        Some(Served::new(handler))
    }

    fn member_payload(id: [u8; 32], device: &str) -> CertPayload {
        CertPayload {
            endpoint_id: id.to_vec(),
            device_uuid: device.to_string(),
            user_id: "u".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            // A live-fleet-shaped lifetime: the member-cert ceiling refuses
            // a far-future expiry at the real clock these tests install at.
            not_after_unix: now_unix() + 30 * 86_400,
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

    fn snapshot_bytes(
        root: &MeshRoot,
        epoch: u64,
        members: &[([u8; 32], &str)],
        revoked: &[&str],
    ) -> Vec<u8> {
        let certs: Vec<_> = members
            .iter()
            .map(|(id, dev)| root.mint(member_payload(*id, dev)).unwrap())
            .collect();
        root.sign_snapshot(epoch, &certs, revoked)
            .expect("sign snapshot")
            .encode_to_vec()
    }

    /// As [`snapshot_bytes`], with `keyless` members' capability slots empty
    /// (coordinator-roles part 1).
    fn snapshot_bytes_keyless(
        root: &MeshRoot,
        epoch: u64,
        members: &[([u8; 32], &str)],
        keyless: &[[u8; 32]],
    ) -> Vec<u8> {
        let certs: Vec<_> = members
            .iter()
            .map(|(id, dev)| {
                let mut payload = member_payload(*id, dev);
                if keyless.contains(id) {
                    payload.capability_pubkey = vec![];
                }
                root.mint(payload).unwrap()
            })
            .collect();
        root.sign_snapshot(epoch, &certs, &[])
            .expect("sign snapshot")
            .encode_to_vec()
    }

    /// A relay-bearing snapshot (byzantion/5.3 — minted through the 5.1
    /// `sign_snapshot_with_relays` path, roles force-stamped by mint).
    fn snapshot_bytes_with_relays(
        root: &MeshRoot,
        epoch: u64,
        members: &[([u8; 32], &str)],
        relays: &[(&str, &str)],
    ) -> Vec<u8> {
        let certs: Vec<_> = members
            .iter()
            .map(|(id, dev)| root.mint(member_payload(*id, dev)).unwrap())
            .collect();
        let entries: Vec<proxenos_mesh_cert::RelayEntry> = relays
            .iter()
            .map(|(name, url)| proxenos_mesh_cert::RelayEntry {
                name: name.to_string(),
                url: url.to_string(),
                roles: 0, // force-stamped by mint
                region: String::new(),
            })
            .collect();
        root.sign_snapshot_with_relays(epoch, &certs, &[], &entries)
            .unwrap()
            .encode_to_vec()
    }

    fn set_from(bytes: &[u8], root_pub: &[u8]) -> AuthorizedSet {
        AuthorizedSet::from_snapshot(
            &SignedSnapshot::decode(bytes).unwrap(),
            root_pub,
            now_unix(),
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap()
    }

    /// Start a supervisor with the test tap installed.
    /// A stand-in coordinator id for tests that model ONE directory source.
    /// R29 keys the directory by the coordinator that answered; a test with a
    /// single source keeps its pre-R29 semantics exactly (its own empty
    /// listing still clears its own slice).
    const TEST_COORD: MeshId = [0xc0; 32];

    impl SupervisorCore {
        /// A test's own connection as a dial leg holds it before registration:
        /// a candidate this core's registrar can promote.
        fn dialed(&self, conn: Arc<dyn MeshConn>) -> Arc<Candidate> {
            Arc::new(self.registrar.candidate_over(conn, ConnSide::Outgoing))
        }

        /// Registration of a test's own connection, as the production callers
        /// hand one over: as a candidate of the side that opened it.
        fn register_stub(&mut self, conn: Arc<dyn MeshConn>, direction: Direction) -> bool {
            let side = match direction {
                Direction::TheyDialed => ConnSide::Incoming,
                Direction::WeDialed => ConnSide::Outgoing,
            };
            self.register(Arc::new(self.registrar.candidate_over(conn, side)))
                .is_some()
        }
    }

    async fn start_tapped(cfg: MeshConfig) -> (mpsc::UnboundedReceiver<TapEvent>, MeshSupervisor) {
        let mut sup = MeshSupervisor::start(cfg).await.unwrap();
        let (tx, rx) = mpsc::unbounded_channel();
        sup.core.tap = Some(tx);
        (rx, sup)
    }

    async fn await_tap(
        rx: &mut mpsc::UnboundedReceiver<TapEvent>,
        what: &str,
        mut pred: impl FnMut(&TapEvent) -> bool,
    ) -> TapEvent {
        tokio::time::timeout(PATIENCE, async {
            loop {
                let ev = rx.recv().await.expect("tap closed");
                if pred(&ev) {
                    return ev;
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("timeout waiting for tap event: {what}"))
    }

    /// A raw seam peer that accepts inbound connections (driving their
    /// handshakes), holds them, and reports each one's close cause.
    fn spawn_close_reporter(t: Arc<IrohTransport>) -> mpsc::UnboundedReceiver<CloseCause> {
        let (tx, rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Ok(conn) = t.accept().await {
                let conn = conn.into_conn_for_test();
                let tx = tx.clone();
                tokio::spawn(async move {
                    let cause = conn.closed().await;
                    let _ = tx.send(cause);
                });
            }
        });
        rx
    }

    /// Keepalive knobs that never fire within a test (for scenarios about
    /// teardown, not liveness): the first ping goes out immediately, but no
    /// miss can accumulate before the ten-minute second tick.
    fn inert_keepalive() -> KeepaliveConfig {
        KeepaliveConfig {
            interval: Duration::from_secs(600),
            degraded_misses: 2,
            gone_misses: 4,
        }
    }

    /// A temporary directory for a seat's files. On Windows it is taken into
    /// the daemon's custody first (Astra review A8-02): the root and snapshot
    /// reads refuse a file, or a directory, granting anyone but this account
    /// and SYSTEM, and a bare temporary directory carries the profile's
    /// entries (the CI lane's grant `BUILTIN\Administrators`, review record
    /// §Corrections). Elsewhere it is the plain temporary directory.
    fn custody_tempdir() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        #[cfg(windows)]
        proxenos_ipc::adopt_owner_only_dir(
            tmp.path(),
            &proxenos_ipc::current_process_user_sid().unwrap(),
        )
        .unwrap();
        tmp
    }

    struct Paths {
        root_pub: std::path::PathBuf,
        snapshot: std::path::PathBuf,
        key: std::path::PathBuf,
    }

    fn write_paths(dir: &Path, root: &MeshRoot, snapshot_bytes: &[u8]) -> Paths {
        let paths = Paths {
            root_pub: dir.join("root-pub.sec1"),
            snapshot: dir.join("snapshot.bin"),
            key: dir.join("mesh/transport.key"),
        };
        std::fs::write(&paths.root_pub, root.root_public_sec1()).unwrap();
        std::fs::write(&paths.snapshot, snapshot_bytes).unwrap();
        paths
    }

    fn config(
        paths: &Paths,
        keepalive: KeepaliveConfig,
        static_peers: Vec<StaticPeer>,
    ) -> MeshConfig {
        MeshConfig {
            root_pub_path: paths.root_pub.clone(),
            snapshot_path: paths.snapshot.clone(),
            kept_list: None,
            transport_key_path: paths.key.clone(),
            capability_key_path: paths.key.with_file_name("capability.key"),
            policy: VerifierPolicy::AllowDevSoftware,
            relay_urls: vec![],
            relay_selection: None,
            relay_auth_token: None,
            managed_relay_suffixes: vec![],
            entitlement_refresh: None,
            keepalive,
            poll_interval: Duration::from_millis(50),
            static_peers,
            coordinators: vec![],
            lan_discovery: false,
            loopback_only: true,
            events: None,
            stoa_handler: None,
            inference_handler: None,
            ssh_handler: None,
            ssh_agent_handler: None,
            advertise_inference: false,
            serve_coordinator: false,
            authorized: None,
        }
    }

    #[tokio::test]
    async fn the_supervisors_root_is_the_file_it_started_on_and_the_gates_anchor() {
        // #676 round 1: the daemon's grant-set installer verifies against
        // `root_pub_sec1()` instead of reading the root a second time, so the
        // getter must hand out exactly the bytes of the root file `start`
        // read, the ones the install gate anchors on: a boot snapshot signed
        // by that root installs, and the getter, the gate's anchor and the
        // file agree byte for byte.
        let dir = custody_tempdir();
        let root = MeshRoot::generate();
        let member = ([7u8; 32], "00000000-0000-4000-8000-0000000000a7");
        let paths = write_paths(dir.path(), &root, &snapshot_bytes(&root, 1, &[member], &[]));
        let on_disk = std::fs::read(&paths.root_pub).unwrap();
        assert_eq!(
            on_disk,
            root.root_public_sec1(),
            "INSTRUMENT: the rig's root"
        );

        let shared = Arc::new(RwLock::new(AuthorizedSet::default()));
        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.authorized = Some(shared.clone());
        let sup = MeshSupervisor::start(cfg).await.unwrap();
        assert_eq!(
            shared.read().unwrap().epoch(),
            1,
            "the gate verified the boot snapshot against this root"
        );
        assert_eq!(sup.root_pub_sec1(), on_disk, "the file start read");
        assert_eq!(sup.root_pub_sec1(), sup.core.root_pub, "the gate's anchor");
    }

    #[tokio::test]
    async fn an_injected_authorized_handle_is_the_one_the_install_gate_writes() {
        // gortyn/1.1: the grant plane reads the live membership set from
        // outside this crate, so the daemon allocates the handle and hands the
        // supervisor a clone. The property that makes that safe is that
        // injection changes who ALLOCATES the lock and never who mutates it —
        // if the gate wrote to some other Arc, an outside reader would sit on a
        // permanently-empty set and every grant verdict would deny
        // subject_seat_not_member with nothing to point at.
        //
        // Asserted through the boot install, which runs synchronously inside
        // `start()` before bind — no timers, no poll tick, no flake surface.
        let dir = custody_tempdir();
        let root = MeshRoot::generate();
        let member = ([1u8; 32], "00000000-0000-4000-8000-0000000000a1");
        let paths = write_paths(dir.path(), &root, &snapshot_bytes(&root, 1, &[member], &[]));

        let shared = Arc::new(RwLock::new(AuthorizedSet::default()));
        assert_eq!(shared.read().unwrap().epoch(), 0, "empty before start");

        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.authorized = Some(shared.clone());
        let _sup = MeshSupervisor::start(cfg).await.unwrap();

        let installed = shared.read().unwrap();
        assert_eq!(
            installed.epoch(),
            1,
            "the gate wrote through the caller's Arc"
        );
        assert!(installed.contains(&member.0));
        assert_eq!(
            installed.sole_device_uuid_of(&member.0),
            Some(member.1),
            "and the seat resolution the grant plane depends on works off it"
        );
    }

    #[tokio::test]
    async fn capability_key_custody_at_startup() {
        // byzantion/3.1's startup posture: absent = Ok(None) — the
        // outbound-refusal posture, never fatal; provisioned = loaded with
        // the seed's public half; present-but-open = startup FAILS (custody
        // is enforced from birth, the transport-key discipline).
        let dir = custody_tempdir();
        let root = MeshRoot::generate();
        let paths = write_paths(dir.path(), &root, b"");
        let cap_path = paths.key.with_file_name("capability.key");

        let sup = MeshSupervisor::start(config(&paths, inert_keepalive(), vec![]))
            .await
            .unwrap();
        assert!(sup.capability_key().is_none());
        assert!(!cap_path.exists(), "startup must never generate the key");
        drop(sup);

        let seed = [3u8; 32];
        std::fs::create_dir_all(cap_path.parent().unwrap()).unwrap();
        std::fs::write(&cap_path, hex(&seed)).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&cap_path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        #[cfg(windows)]
        proxenos_ipc::set_owner_only_acl(&cap_path).unwrap();
        let sup = MeshSupervisor::start(config(&paths, inert_keepalive(), vec![]))
            .await
            .unwrap();
        let expected = proxenos_mesh_cert::CapabilityKey::from_seed(&seed).public_bytes();
        assert_eq!(
            sup.capability_key().map(|k| k.public_bytes()),
            Some(expected)
        );
        drop(sup);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&cap_path, std::fs::Permissions::from_mode(0o640)).unwrap();
            let err = MeshSupervisor::start(config(&paths, inert_keepalive(), vec![]))
                .await
                .err()
                .expect("an open capability keyfile must fail startup");
            assert!(matches!(err, MeshStartError::Keyfile(_)));
        }
    }

    /// A recording stub handler: refuses everything with a fixed reason and
    /// captures (peer, set epoch, envelope-present) per request.
    struct StubHandler {
        seen: std::sync::Mutex<Vec<(MeshId, u64, bool)>>,
    }

    impl StubHandler {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                seen: std::sync::Mutex::new(vec![]),
            })
        }
    }

    #[async_trait::async_trait]
    impl crate::stoa::StoaHandler for StubHandler {
        async fn handle(
            &self,
            peer: MeshId,
            set: AuthorizedSet,
            request: crate::stoa::StoaRequest,
        ) -> crate::stoa::StoaResponse {
            self.seen
                .lock()
                .unwrap()
                .push((peer, set.epoch(), request.envelope.is_some()));
            crate::stoa::StoaResponse {
                body: Some(crate::stoa::stoa_response::Body::Refused(
                    crate::stoa::StoaRefused {
                        reason: "stub".into(),
                    },
                )),
            }
        }
    }

    #[tokio::test]
    async fn stoa_alpn_bound_iff_handler_configured_and_presence_unaffected() {
        // Fail-closed binding (byzantion/3.2): no handler => the ALPN is not
        // offered and a stoa dial cannot connect; with a handler, a member
        // peer round-trips a request stream — and the stoa connection never
        // moves presence (it is transport, not liveness).
        let dir = custody_tempdir();
        let id_s = load_or_create_transport_key(&dir.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        let sk_p = random_secret();
        let id_p = *sk_p.public().as_bytes();
        let root = MeshRoot::generate();
        let snap1 = snapshot_bytes(
            &root,
            1,
            &[
                (id_s, "00000000-0000-4000-8000-0000000000d4"),
                (id_p, "00000000-0000-4000-8000-0000000000d3"),
            ],
            &[],
        );
        let paths = write_paths(dir.path(), &root, &snap1);
        let peer_set = Arc::new(RwLock::new(set_from(&snap1, &root.root_public_sec1())));
        let p = Arc::new(
            IrohTransport::bind_local(
                sk_p,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(peer_set.clone()),
            )
            .await
            .unwrap()
            .0,
        );

        // Without a handler: the dial must fail (ALPN not offered).
        let (mut tap, sup) = start_tapped(config(&paths, inert_keepalive(), vec![])).await;
        let s_hints = sup.bound_sockets();
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));
        let refused =
            tokio::time::timeout(PATIENCE, p.dial_for_test(id_s, &s_hints, STOA_ALPN)).await;
        assert!(
            matches!(refused, Ok(Err(_))),
            "stoa dial without a configured handler must be refused"
        );
        token.cancel();
        run.await.unwrap();

        // With a handler: the round trip works, the handler sees the
        // TLS-verified peer + the CURRENT set + the envelope, and no
        // presence event fires for the stoa-only peer.
        let handler = StubHandler::new();
        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.transport_key_path = dir.path().join("mesh2/transport.key");
        cfg.stoa_handler = Some(handler.clone());
        let (mut tap2, sup) = start_tapped(cfg).await;
        let id_s2 = sup.local_id();
        // dev-s2's cert: re-sign the world at epoch 2 including it (fresh
        // supervisor, fresh key — the snapshot must admit the dialer too),
        // and update P's admission set symmetrically (P's dial-side hook
        // must admit id_s2).
        let snap = snapshot_bytes(
            &root,
            2,
            &[
                (id_s2, "00000000-0000-4000-8000-0000000000d6"),
                (id_p, "00000000-0000-4000-8000-0000000000d3"),
            ],
            &[],
        );
        std::fs::write(&paths.snapshot, &snap).unwrap();
        *peer_set.write().unwrap() = set_from(&snap, &root.root_public_sec1());
        let s_hints = sup.bound_sockets();
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));

        // Wait out the poll that installs epoch 2 (admits dev-p), then dial.
        await_tap(&mut tap2, "epoch-2 install", |e| {
            matches!(e, TapEvent::SnapshotInstalled { epoch: 2, .. })
        })
        .await;
        let conn = tokio::time::timeout(PATIENCE, p.dial_for_test(id_s2, &s_hints, STOA_ALPN))
            .await
            .expect("stoa dial timed out")
            .expect("stoa dial with a configured handler must be admitted");
        let mut stream = conn.open_stream().await.unwrap();
        let request = crate::stoa::StoaRequest {
            envelope: Some(proxenos_mesh_cert::CapabilityEnvelope {
                payload: vec![1],
                sig: vec![2],
            }),
            op: Some(stoa_request::Op::QueryAudit(
                proxenos_proto::ipc::QueryAuditLogRequest::default(),
            )),
        };
        crate::coord::write_frame(&mut stream, &request)
            .await
            .unwrap();
        let response: crate::stoa::StoaResponse =
            tokio::time::timeout(PATIENCE, crate::coord::read_frame(&mut stream))
                .await
                .expect("stoa response timed out")
                .unwrap();
        match response.body {
            Some(crate::stoa::stoa_response::Body::Refused(r)) => assert_eq!(r.reason, "stub"),
            other => panic!("expected the stub refusal, got {other:?}"),
        }
        let seen = handler.seen.lock().unwrap().clone();
        assert_eq!(seen, vec![(id_p, 2, true)]);

        // The stoa connection registered (sweep coverage) but never fed
        // presence: drain the tap and assert no presence event for dev-p.
        drop(conn);
        token.cancel();
        run.await.unwrap();
        let mut saw_registered = false;
        while let Ok(ev) = tap2.try_recv() {
            match ev {
                TapEvent::Registered { peer, .. } if peer == id_p => saw_registered = true,
                TapEvent::Presence { peer, .. } => {
                    assert_ne!(peer, id_p, "a stoa connection must never move presence");
                }
                _ => {}
            }
        }
        assert!(
            saw_registered,
            "the stoa connection must register (sweep coverage)"
        );
        let _ = tap.try_recv();
    }

    /// The ALPN registry is APPEND-ONLY and every string in it is
    /// wire-visible forever, so the LITERALS are pinned against the symbols
    /// here. Every other test in this crate refers to an ALPN by its
    /// constant and would therefore accept any value: a typo in a const
    /// would ship green into a registry that can never be corrected, only
    /// appended to. The doc-citation lint does not cover this — it compares
    /// numeric constants only.
    #[test]
    fn alpn_registry_literals_are_frozen() {
        assert_eq!(PRESENCE_ALPN, b"proxenos/presence/1".as_slice());
        assert_eq!(STOA_ALPN, b"proxenos/stoa/1".as_slice());
        assert_eq!(INFERENCE_ALPN, b"proxenos/inference/1".as_slice());
        assert_eq!(COORD_ALPN, b"proxenos/coord/1".as_slice());
        assert_eq!(SSH_ALPN, b"proxenos/ssh/1".as_slice());
        assert_eq!(SSH_AGENT_ALPN, b"proxenos/ssh-agent/1".as_slice());
    }

    /// Enough of an [`InferenceHandler`] to make the inference ALPN bind, so
    /// the ssh test can turn every conditional service ON. Refusing needs no
    /// body channel.
    struct StubInference;

    #[async_trait::async_trait]
    impl InferenceHandler for StubInference {
        async fn refused(
            &self,
            _peer: MeshId,
            _header: &crate::inference::InfHeader,
            reason: &'static str,
        ) {
            panic!("refused {reason}");
        }

        async fn admit(
            &self,
            _peer: MeshId,
            _set: AuthorizedSet,
            _header: &crate::inference::InfHeader,
        ) -> Result<(), String> {
            Ok(())
        }

        async fn serve(
            &self,
            _peer: MeshId,
            _set: AuthorizedSet,
            _header: crate::inference::InfHeader,
            _body: crate::inference::RequestBody,
        ) -> crate::inference::InferenceOutcome {
            crate::inference::InferenceOutcome::Refused {
                reason: "stub".into(),
            }
        }
    }

    /// gortyn/1.1 PR-2: `proxenos/ssh/1` binds FAIL-CLOSED — offered iff
    /// `[mesh].serve_ssh` configured a handler, and never otherwise. The
    /// outside-in twin of
    /// `register_routes_ssh_fail_closed_inbound_and_registers_the_outbound_dial_leg`:
    /// this one proves what reaches `start()`'s offer list, that one proves the
    /// routing arm.
    ///
    /// The handler-off leg is the load-bearing half. It runs against a
    /// supervisor with EVERY other conditional service ON, so a refusal cannot
    /// be "this supervisor refuses everything" and a push mis-gated on any
    /// OTHER service's condition is caught. The serving-on leg is a second
    /// supervisor, because the offer list is fixed at `start()`.
    #[tokio::test]
    async fn ssh_alpn_binds_fail_closed_on_a_configured_handler() {
        let dir = custody_tempdir();
        let id_s = load_or_create_transport_key(&dir.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        let sk_p = random_secret();
        let id_p = *sk_p.public().as_bytes();
        let root = MeshRoot::generate();
        let snap1 = snapshot_bytes(
            &root,
            1,
            &[
                (id_s, "00000000-0000-4000-8000-0000000000d4"),
                (id_p, "00000000-0000-4000-8000-0000000000d3"),
            ],
            &[],
        );
        let paths = write_paths(dir.path(), &root, &snap1);
        let peer_set = Arc::new(RwLock::new(set_from(&snap1, &root.root_public_sec1())));
        let p = Arc::new(
            IrohTransport::bind_local(
                sk_p,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(peer_set.clone()),
            )
            .await
            .unwrap()
            .0,
        );

        // Turn EVERY conditional service ON. Against an all-services-off
        // supervisor this test would prove only "nothing but presence is
        // bound", which a mis-conditioned ssh push also satisfies; with all
        // three conditions true, a push mis-gated on ANY of them is caught.
        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.stoa_handler = Some(StubHandler::new());
        cfg.inference_handler = Some(Arc::new(StubInference));
        cfg.serve_coordinator = true;
        let (_tap, sup) = start_tapped(cfg).await;
        let s_hints = sup.bound_sockets();
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));

        // Liveness FIRST, so a later refusal cannot be an accept loop that
        // was not yet polled: presence is always bound...
        let presence =
            tokio::time::timeout(PATIENCE, p.dial_for_test(id_s, &s_hints, PRESENCE_ALPN)).await;
        assert!(
            matches!(presence, Ok(Ok(_))),
            "presence stays bound alongside the reserved name"
        );
        // ...and EVERY configured service binds, so refusal is not this
        // supervisor's blanket answer to every dial, and no service
        // condition can be the one an ssh push was wrongly gated on.
        for (alpn, what) in [
            (STOA_ALPN, "stoa"),
            (INFERENCE_ALPN, "inference"),
            (COORD_ALPN, "coord"),
        ] {
            let ok = tokio::time::timeout(PATIENCE, p.dial_for_test(id_s, &s_hints, alpn)).await;
            assert!(
                matches!(ok, Ok(Ok(_))),
                "a configured {what} handler binds its ALPN — the offer list is non-trivial"
            );
        }

        // dev-p is a MEMBER and the endpoint is demonstrably serving all four
        // bound ALPNs, so this refusal is the unoffered ssh ALPN — not
        // admission, not liveness, not a blanket refusal.
        let refused =
            tokio::time::timeout(PATIENCE, p.dial_for_test(id_s, &s_hints, SSH_ALPN)).await;
        assert!(
            matches!(refused, Ok(Err(_))),
            "no configured handler must mean no ssh ALPN"
        );
        token.cancel();
        run.await.unwrap();

        // Serving ON: the same fixture with a handler configured offers it.
        // A fresh supervisor because `start()` fixes the offer list; a fresh
        // transport key directory for the same reason.
        let dir2 = custody_tempdir();
        let id_s2 = load_or_create_transport_key(&dir2.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        let sk_p2 = random_secret();
        let id_p2 = *sk_p2.public().as_bytes();
        let snap2 = snapshot_bytes(
            &root,
            1,
            &[
                (id_s2, "00000000-0000-4000-8000-0000000000d4"),
                (id_p2, "00000000-0000-4000-8000-0000000000d3"),
            ],
            &[],
        );
        let paths2 = write_paths(dir2.path(), &root, &snap2);
        let peer_set2 = Arc::new(RwLock::new(set_from(&snap2, &root.root_public_sec1())));
        let p2 = Arc::new(
            IrohTransport::bind_local(
                sk_p2,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(peer_set2.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut cfg2 = config(&paths2, inert_keepalive(), vec![]);
        cfg2.ssh_handler = Some(Arc::new(StubSsh {
            admit: true,
            retain: true,
        }));
        let (_tap2, sup2) = start_tapped(cfg2).await;
        let s_hints2 = sup2.bound_sockets();
        let token2 = CancellationToken::new();
        let run2 = tokio::spawn(sup2.run(token2.clone()));
        let offered =
            tokio::time::timeout(PATIENCE, p2.dial_for_test(id_s2, &s_hints2, SSH_ALPN)).await;
        assert!(
            matches!(offered, Ok(Ok(_))),
            "a configured ssh handler binds proxenos/ssh/1"
        );
        token2.cancel();
        run2.await.unwrap();
    }

    #[tokio::test]
    async fn sweep_kills_inflight_stoa_conn_on_epoch_advance() {
        // The epoch sweep covers stoa connections like any other: a revoked
        // peer's held-open stoa connection dies on the next poll tick with
        // the revoked close code.
        let dir = custody_tempdir();
        let id_s = load_or_create_transport_key(&dir.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        let sk_p = random_secret();
        let id_p = *sk_p.public().as_bytes();
        let root = MeshRoot::generate();
        let members = [
            (id_s, "00000000-0000-4000-8000-0000000000d4"),
            (id_p, "00000000-0000-4000-8000-0000000000d3"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let snap2 = snapshot_bytes(
            &root,
            2,
            &members,
            &["00000000-0000-4000-8000-0000000000d3"],
        );
        let paths = write_paths(dir.path(), &root, &snap1);
        let peer_set = Arc::new(RwLock::new(set_from(&snap1, &root.root_public_sec1())));
        let p = Arc::new(
            IrohTransport::bind_local(
                sk_p,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(peer_set),
            )
            .await
            .unwrap()
            .0,
        );

        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.stoa_handler = Some(StubHandler::new());
        let (mut tap, sup) = start_tapped(cfg).await;
        let s_hints = sup.bound_sockets();
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));

        let conn = tokio::time::timeout(PATIENCE, p.dial_for_test(id_s, &s_hints, STOA_ALPN))
            .await
            .expect("stoa dial timed out")
            .expect("member stoa dial must be admitted");
        await_tap(
            &mut tap,
            "stoa registered",
            |e| matches!(e, TapEvent::Registered { peer, .. } if *peer == id_p),
        )
        .await;

        // Revoke dev-p; the 50 ms poll installs + sweeps.
        std::fs::write(&paths.snapshot, &snap2).unwrap();
        let cause = tokio::time::timeout(PATIENCE, conn.closed())
            .await
            .expect("the sweep must close the in-flight stoa connection");
        match cause {
            CloseCause::Peer { code, .. } => assert_eq!(code, u64::from(crate::CLOSE_REVOKED)),
            other => panic!("expected the revoked close, got {other:?}"),
        }
        token.cancel();
        run.await.unwrap();
    }

    #[tokio::test]
    async fn outbound_stoa_call_refuses_keyless_then_round_trips() {
        // The outbound arm's postures, end to end at the mesh layer:
        // keyless => NoCapabilityKey naming the keyfile (the phase-3 rider);
        // self-not-in-set => SelfNotInSet; unknown peer => UnknownPeer;
        // provisioned + both members => mint (issuer/audience/on_behalf_of
        // verified by the serving side's decode) and the origin-tagged
        // result comes back.
        let dir = custody_tempdir();
        let id_s = load_or_create_transport_key(&dir.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        let sk_p = random_secret();
        let id_p = *sk_p.public().as_bytes();
        let root = MeshRoot::generate();
        // Epoch 1 contains ONLY dev-p: the issuer resolves the audience but
        // not itself (the SelfNotInSet posture); epoch 2 adds dev-s.
        let snap1 = snapshot_bytes(
            &root,
            1,
            &[(id_p, "00000000-0000-4000-8000-0000000000d3")],
            &[],
        );
        let snap2 = snapshot_bytes(
            &root,
            2,
            &[
                (id_s, "00000000-0000-4000-8000-0000000000d4"),
                (id_p, "00000000-0000-4000-8000-0000000000d3"),
            ],
            &[],
        );
        let paths = write_paths(dir.path(), &root, &snap1);

        // The raw seam peer serves a canned stoa result and reports what the
        // request frame carried.
        let full_set = Arc::new(RwLock::new(set_from(&snap2, &root.root_public_sec1())));
        let p = Arc::new(
            IrohTransport::bind_local(
                sk_p,
                vec![PRESENCE_ALPN.to_vec(), STOA_ALPN.to_vec()],
                AdmissionHook::new(full_set),
            )
            .await
            .unwrap()
            .0,
        );
        let (seen_tx, mut seen_rx) = mpsc::unbounded_channel();
        {
            let p = p.clone();
            tokio::spawn(async move {
                let mut held = vec![];
                while let Ok(conn) = p.accept().await {
                    let conn = conn.into_conn_for_test();
                    if conn.alpn() != STOA_ALPN {
                        held.push(conn); // hold presence redials open, inert
                        continue;
                    }
                    let mut stream = conn.accept_stream().await.unwrap();
                    let req: crate::stoa::StoaRequest =
                        crate::coord::read_frame(&mut stream).await.unwrap();
                    let payload = proxenos_mesh_cert::CapabilityEnvelopePayload::decode(
                        req.envelope.as_ref().unwrap().payload.as_slice(),
                    )
                    .unwrap();
                    let _ = seen_tx.send(payload);
                    let resp = crate::stoa::StoaResponse {
                        body: Some(crate::stoa::stoa_response::Body::QueryAudit(
                            crate::stoa::StoaQueryAuditResult {
                                origin_device_uuid: "00000000-0000-4000-8000-0000000000d3".into(),
                                response: Some(
                                    proxenos_proto::ipc::QueryAuditLogResponse::default(),
                                ),
                            },
                        )),
                    };
                    crate::coord::write_frame(&mut stream, &resp).await.unwrap();
                    held.push(conn);
                }
            });
        }

        // Keyless supervisor: the refusal names the keyfile.
        let static_p = vec![StaticPeer {
            id: id_p,
            relay_url: None,
            hints: p.bound_sockets(),
        }];
        let cap_path = paths.key.with_file_name("capability.key");
        let cfg = config(&paths, inert_keepalive(), static_p.clone());
        let sup = MeshSupervisor::start(cfg).await.unwrap();
        let client = sup.stoa_client();
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));
        let err = client
            .query_peer_audit(
                "00000000-0000-4000-8000-0000000000d3".into(),
                b"grant".to_vec(),
                "session-1".into(),
                proxenos_proto::ipc::QueryAuditLogRequest::default(),
            )
            .await
            .unwrap_err();
        match err {
            crate::MeshCallError::NoCapabilityKey { path } => assert_eq!(path, cap_path),
            other => panic!("expected NoCapabilityKey, got {other:?}"),
        }
        token.cancel();
        run.await.unwrap();

        // Provision the key; epoch 1 (audience-only) => SelfNotInSet.
        let seed = [7u8; 32];
        std::fs::write(&cap_path, hex(&seed)).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&cap_path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        #[cfg(windows)]
        proxenos_ipc::set_owner_only_acl(&cap_path).unwrap();
        let (mut tap, sup) = start_tapped(config(&paths, inert_keepalive(), static_p)).await;
        let client = sup.stoa_client();
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));
        let err = client
            .query_peer_audit(
                "00000000-0000-4000-8000-0000000000d3".into(),
                b"grant".to_vec(),
                "session-1".into(),
                proxenos_proto::ipc::QueryAuditLogRequest::default(),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(err, crate::MeshCallError::SelfNotInSet),
            "issuer outside its own set must refuse: {err:?}"
        );

        // Epoch 2 (both members): unknown peers refuse; dev-p round-trips.
        std::fs::write(&paths.snapshot, &snap2).unwrap();
        await_tap(&mut tap, "epoch-2 install", |e| {
            matches!(e, TapEvent::SnapshotInstalled { epoch: 2, .. })
        })
        .await;
        let err = client
            .query_peer_audit(
                "00000000-0000-4000-8000-6e6f626f6479".into(),
                b"grant".to_vec(),
                "session-1".into(),
                proxenos_proto::ipc::QueryAuditLogRequest::default(),
            )
            .await
            .unwrap_err();
        assert!(matches!(err, crate::MeshCallError::UnknownPeer(_)));

        let result = tokio::time::timeout(
            PATIENCE,
            client.query_peer_audit(
                "00000000-0000-4000-8000-0000000000d3".into(),
                b"grant".to_vec(),
                "session-1".into(),
                proxenos_proto::ipc::QueryAuditLogRequest::default(),
            ),
        )
        .await
        .expect("outbound stoa call timed out")
        .expect("the provisioned two-member call must succeed");
        assert_eq!(
            result.origin_device_uuid,
            "00000000-0000-4000-8000-0000000000d3"
        );
        assert!(result.response.is_some());

        // The serving side saw the minted envelope's attribution payload.
        let payload = seen_rx.recv().await.expect("the peer saw the request");
        assert_eq!(
            payload.issuer_device_uuid,
            "00000000-0000-4000-8000-0000000000d4"
        );
        assert_eq!(
            payload.audience_device_uuid,
            "00000000-0000-4000-8000-0000000000d3"
        );
        assert_eq!(payload.on_behalf_of_session, "session-1");
        assert_eq!(payload.grant_payload, b"grant");
        assert_eq!(
            payload.expires_at_unix - payload.issued_at_unix,
            proxenos_mesh_cert::ENVELOPE_DEFAULT_TTL_SECS
        );

        token.cancel();
        run.await.unwrap();
    }

    #[tokio::test]
    async fn teardown_on_epoch_advance_closes_both_directions_and_spares_unaffected() {
        let dir = custody_tempdir();
        // The supervisor's key must exist before minting (certs bind the id).
        let key_path = dir.path().join("mesh/transport.key");
        let id_a = load_or_create_transport_key(&key_path)
            .unwrap()
            .endpoint_id();
        let (sk_d, sk_b) = (random_secret(), random_secret());
        let (id_d, id_b) = (*sk_d.public().as_bytes(), *sk_b.public().as_bytes());
        let root = MeshRoot::generate();
        let members = [
            (id_a, "00000000-0000-4000-8000-0000000000da"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
            (id_b, "00000000-0000-4000-8000-0000000000db"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let snap2 = snapshot_bytes(
            &root,
            2,
            &members,
            &["00000000-0000-4000-8000-0000000000dd"],
        );
        let paths = write_paths(dir.path(), &root, &snap1);

        // d and b are raw seam peers on the epoch-1 set — d deliberately
        // KEEPS it after the revocation (the stale-map dialer).
        let peer_set = Arc::new(RwLock::new(set_from(&snap1, &root.root_public_sec1())));
        let d = Arc::new(
            IrohTransport::bind_local(
                sk_d,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(peer_set.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let b = Arc::new(
            IrohTransport::bind_local(
                sk_b,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(peer_set),
            )
            .await
            .unwrap()
            .0,
        );
        let mut d_causes = spawn_close_reporter(d.clone());

        // S static-dials d only; b will dial in (inbound-only).
        let cfg = config(
            &paths,
            inert_keepalive(),
            vec![StaticPeer {
                id: id_d,
                relay_url: None,
                hints: d.bound_sockets(),
            }],
        );
        let (mut tap, sup) = start_tapped(cfg).await;
        assert_eq!(sup.local_id(), id_a);
        let s_hints = sup.bound_sockets();
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));

        // Both directions with d, plus the unaffected inbound b.
        await_tap(
            &mut tap,
            "we_dialed d",
            |e| matches!(e, TapEvent::Registered { peer, direction: "we_dialed" } if *peer == id_d),
        )
        .await;
        let d_conn = d
            .dial_for_test(id_a, &s_hints, PRESENCE_ALPN)
            .await
            .unwrap();
        await_tap(&mut tap, "they_dialed d", |e| {
            matches!(e, TapEvent::Registered { peer, direction: "they_dialed" } if *peer == id_d)
        })
        .await;
        let b_conn = b
            .dial_for_test(id_a, &s_hints, PRESENCE_ALPN)
            .await
            .unwrap();
        await_tap(
            &mut tap,
            "they_dialed b",
            |e| matches!(e, TapEvent::Registered { peer, .. } if *peer == id_b),
        )
        .await;

        // THE SWAP: the epoch-2 snapshot (d revoked) lands on S's file.
        std::fs::write(&paths.snapshot, &snap2).unwrap();

        // Both of d's connections close, reason revoked; presence goes gone.
        for i in 0..2 {
            let ev = await_tap(
                &mut tap,
                "conn_closed(revoked) for d",
                |e| matches!(e, TapEvent::Closed { peer, .. } if *peer == id_d),
            )
            .await;
            match ev {
                TapEvent::Closed { reason, .. } => {
                    assert_eq!(reason, "revoked", "close #{i} reason");
                }
                _ => unreachable!(),
            }
        }
        await_tap(&mut tap, "presence gone(revoked) for d", |e| {
            matches!(
                e,
                TapEvent::Presence { peer, to, reason, .. }
                    if *peer == id_d && to == "gone" && reason == "revoked"
            )
        })
        .await;

        // d OBSERVED the application close on both directions: its dialed
        // conn and its accepted conn each carry (2, "revoked").
        let expect = CloseCause::Peer {
            code: 2,
            reason: b"revoked".to_vec(),
        };
        let dialed_cause = tokio::time::timeout(PATIENCE, d_conn.closed())
            .await
            .expect("d's dialed conn close");
        assert_eq!(dialed_cause, expect);
        let accepted_cause = tokio::time::timeout(PATIENCE, d_causes.recv())
            .await
            .expect("d's accepted conn close")
            .unwrap();
        assert_eq!(accepted_cause, expect);

        // The revoked stale-map dialer redials: d's OWN hook (epoch 1) still
        // allows, so the refusal is S's admission. The reject may surface as
        // a dial error OR as an immediate (1, unauthorized) close on a
        // transiently-established connection — the H1 property is that it
        // never reaches S's application layer (the tap-silence check below).
        match d.dial_for_test(id_a, &s_hints, PRESENCE_ALPN).await {
            Err(_) => {}
            Ok(conn) => {
                let cause = tokio::time::timeout(PATIENCE, conn.closed())
                    .await
                    .expect("refused redial must die");
                assert_eq!(
                    cause,
                    CloseCause::Peer {
                        code: 1,
                        reason: b"unauthorized: endpoint not in mesh membership".to_vec(),
                    },
                    "the refusal is S's admission reject"
                );
            }
        }

        // S never redials d, and b is unaffected throughout: several poll
        // ticks of tap silence for both.
        tokio::time::sleep(Duration::from_millis(400)).await;
        while let Ok(ev) = tap.try_recv() {
            match &ev {
                TapEvent::Registered { peer, .. } => {
                    assert_ne!(*peer, id_d, "revoked peer must not be redialed: {ev:?}");
                }
                TapEvent::Closed { peer, .. } | TapEvent::Presence { peer, .. } => {
                    assert_ne!(*peer, id_b, "unaffected peer must stay up: {ev:?}");
                }
                TapEvent::PathReport { peer, .. } => {
                    // A report for d after the sweep would mean a supervised
                    // connection survived the revocation.
                    assert_ne!(*peer, id_d, "no telemetry for a torn-down peer: {ev:?}");
                }
                // No coordinator is configured in this scenario; nothing to
                // assert on the 2.1 events. No relays either (5.3).
                TapEvent::SnapshotInstalled { .. }
                | TapEvent::Directory { .. }
                | TapEvent::RelayReconciled { .. }
                | TapEvent::RelayAuthCycled { .. }
                | TapEvent::ForcedVoucherRefresh { .. }
                | TapEvent::RelayHintStripped { .. } => {}
            }
        }
        assert!(
            tokio::time::timeout(Duration::from_millis(100), b_conn.closed())
                .await
                .is_err(),
            "unaffected peer's connection stayed open"
        );

        token.cancel();
        run.await.unwrap();
    }

    #[tokio::test]
    async fn equal_or_lower_epoch_is_refused_and_tears_nothing_down() {
        let dir = custody_tempdir();
        let key_path = dir.path().join("mesh/transport.key");
        let id_a = load_or_create_transport_key(&key_path)
            .unwrap()
            .endpoint_id();
        let sk_d = random_secret();
        let id_d = *sk_d.public().as_bytes();
        let root = MeshRoot::generate();
        let members = [
            (id_a, "00000000-0000-4000-8000-0000000000da"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        // S BOOTS on epoch 2 (nobody revoked); the refusal candidates are a
        // LOWER epoch and a DIFFERENT same-epoch snapshot, both revoking d.
        let snap2 = snapshot_bytes(&root, 2, &members, &[]);
        let snap1_revoking = snapshot_bytes(
            &root,
            1,
            &members,
            &["00000000-0000-4000-8000-0000000000dd"],
        );
        let snap2_revoking = snapshot_bytes(
            &root,
            2,
            &members,
            &["00000000-0000-4000-8000-0000000000dd"],
        );
        let snap3_revoking = snapshot_bytes(
            &root,
            3,
            &members,
            &["00000000-0000-4000-8000-0000000000dd"],
        );
        let paths = write_paths(dir.path(), &root, &snap2);

        let peer_set = Arc::new(RwLock::new(set_from(&snap2, &root.root_public_sec1())));
        let d = Arc::new(
            IrohTransport::bind_local(
                sk_d,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(peer_set),
            )
            .await
            .unwrap()
            .0,
        );
        let mut d_causes = spawn_close_reporter(d.clone());

        let cfg = config(
            &paths,
            inert_keepalive(),
            vec![StaticPeer {
                id: id_d,
                relay_url: None,
                hints: d.bound_sockets(),
            }],
        );
        let (mut tap, sup) = start_tapped(cfg).await;
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));
        await_tap(
            &mut tap,
            "we_dialed d",
            |e| matches!(e, TapEvent::Registered { peer, .. } if *peer == id_d),
        )
        .await;

        // Lower epoch: refused, NO teardown across several poll ticks.
        std::fs::write(&paths.snapshot, &snap1_revoking).unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        // Equal epoch (different bytes): refused, NO teardown.
        std::fs::write(&paths.snapshot, &snap2_revoking).unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        while let Ok(ev) = tap.try_recv() {
            assert!(
                !matches!(ev, TapEvent::Closed { .. }),
                "equal/lower epoch must tear nothing down: {ev:?}"
            );
        }

        // A GREATER epoch with the same revocation proves the swap mechanism
        // works — the refusals above were the epoch contract, not breakage.
        std::fs::write(&paths.snapshot, &snap3_revoking).unwrap();
        let ev = await_tap(
            &mut tap,
            "conn_closed(revoked) for d",
            |e| matches!(e, TapEvent::Closed { peer, .. } if *peer == id_d),
        )
        .await;
        assert!(matches!(ev, TapEvent::Closed { reason, .. } if reason == "revoked"));
        let cause = tokio::time::timeout(PATIENCE, d_causes.recv())
            .await
            .expect("d observed the close")
            .unwrap();
        assert_eq!(
            cause,
            CloseCause::Peer {
                code: 2,
                reason: b"revoked".to_vec(),
            }
        );

        token.cancel();
        run.await.unwrap();
    }

    #[tokio::test]
    async fn keepalive_timeout_degrades_then_goes_gone_with_the_close_observed() {
        let dir = custody_tempdir();
        let key_path = dir.path().join("mesh/transport.key");
        let id_a = load_or_create_transport_key(&key_path)
            .unwrap()
            .endpoint_id();
        let sk_p = random_secret();
        let id_p = *sk_p.public().as_bytes();
        let root = MeshRoot::generate();
        let members = [
            (id_a, "00000000-0000-4000-8000-0000000000da"),
            (id_p, "00000000-0000-4000-8000-0000000000d3"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let paths = write_paths(dir.path(), &root, &snap1);

        // p accepts and holds the connection but never speaks the keepalive
        // protocol (a wedged application over a live transport — exactly the
        // case the keepalive verdict exists for).
        let peer_set = Arc::new(RwLock::new(set_from(&snap1, &root.root_public_sec1())));
        let p = Arc::new(
            IrohTransport::bind_local(
                sk_p,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(peer_set),
            )
            .await
            .unwrap()
            .0,
        );
        let mut p_causes = spawn_close_reporter(p.clone());

        let cfg = config(
            &paths,
            KeepaliveConfig {
                interval: Duration::from_millis(50),
                degraded_misses: 2,
                gone_misses: 4,
            },
            vec![StaticPeer {
                id: id_p,
                relay_url: None,
                hints: p.bound_sockets(),
            }],
        );
        let (mut tap, sup) = start_tapped(cfg).await;
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));

        // The full observed presence arc: connected → degraded → gone.
        await_tap(&mut tap, "presence up", |e| {
            matches!(
                e,
                TapEvent::Presence { peer, to, reason, .. }
                    if *peer == id_p && to == "up" && reason == "connected"
            )
        })
        .await;
        let degraded = await_tap(&mut tap, "presence degraded", |e| {
            matches!(
                e,
                TapEvent::Presence { peer, to, .. } if *peer == id_p && to == "degraded"
            )
        })
        .await;
        assert!(
            matches!(&degraded, TapEvent::Presence { reason, .. } if reason.starts_with("keepalive_missed(")),
            "degraded reason names the observed misses: {degraded:?}"
        );
        await_tap(&mut tap, "conn_closed keepalive_timeout", |e| {
            matches!(
                e,
                TapEvent::Closed { peer, reason } if *peer == id_p && reason == "keepalive_timeout"
            )
        })
        .await;
        await_tap(&mut tap, "presence gone(keepalive_timeout)", |e| {
            matches!(
                e,
                TapEvent::Presence { peer, to, reason, .. }
                    if *peer == id_p && to == "gone" && reason == "keepalive_timeout"
            )
        })
        .await;

        // The peer observed OUR verdict close: (3, "keepalive-timeout").
        let cause = tokio::time::timeout(PATIENCE, p_causes.recv())
            .await
            .expect("p observed the close")
            .unwrap();
        assert_eq!(
            cause,
            CloseCause::Peer {
                code: 3,
                reason: b"keepalive-timeout".to_vec(),
            }
        );

        token.cancel();
        run.await.unwrap();
    }

    /// Owed t9/109: a stopping seat closes its endpoint before `run` returns.
    /// The test's own handle keeps the endpoint alive, so what a dropped one
    /// loses is not observed here.
    #[tokio::test]
    async fn a_stopping_seat_closes_its_endpoint() {
        let dir = custody_tempdir();
        let key = dir.path().join("mesh/transport.key");
        let id = load_or_create_transport_key(&key).unwrap().endpoint_id();
        let root = MeshRoot::generate();
        let snap = snapshot_bytes(
            &root,
            1,
            &[(id, "00000000-0000-4000-8000-0000000000da")],
            &[],
        );
        let paths = write_paths(dir.path(), &root, &snap);
        let (_tap, sup) = start_tapped(config(&paths, inert_keepalive(), vec![])).await;
        let transport = sup.core.transport.clone();
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));
        assert!(!transport.is_closed(), "the control");
        token.cancel();
        tokio::time::timeout(PATIENCE, run)
            .await
            .expect("the loop ends")
            .unwrap();
        assert!(transport.is_closed(), "the endpoint was left open");
    }

    /// The close never makes a stop longer than the drain's own bound, and
    /// takes at most its own. `run`'s one call of it goes unobserved here.
    #[tokio::test(start_paused = true)]
    async fn a_seats_close_that_never_finishes_returns_at_the_lesser_bound() {
        let ms = Duration::from_millis;
        for (at, left, waits) in [
            (
                "the drain ended at once",
                STOP_DRAIN_BOUND,
                STOP_CLOSE_BOUND,
            ),
            (
                "the drain left less than the close's bound",
                ms(300),
                ms(300),
            ),
            ("the drain used it all", ms(0), ms(0)),
        ] {
            let started = tokio::time::Instant::now();
            let mut polled = false;
            let close = std::future::poll_fn(|_| {
                polled = true;
                std::task::Poll::<()>::Pending
            });
            let bounded =
                tokio::time::timeout(STOP_DRAIN_BOUND * 2, close_by(started + left, close)).await;
            assert!(bounded.is_ok(), "{at}: the close outlived its bound");
            assert_eq!(started.elapsed(), waits, "{at}");
            assert!(polled, "{at}: the close was never started");
        }
    }

    #[tokio::test]
    async fn two_supervisors_sustain_up_and_graceful_shutdown_carries_the_cause() {
        let dir_a = custody_tempdir();
        let dir_b = custody_tempdir();
        let key_a = dir_a.path().join("mesh/transport.key");
        let key_b = dir_b.path().join("mesh/transport.key");
        let id_a = load_or_create_transport_key(&key_a).unwrap().endpoint_id();
        let id_b = load_or_create_transport_key(&key_b).unwrap().endpoint_id();
        let root = MeshRoot::generate();
        let members = [
            (id_a, "00000000-0000-4000-8000-0000000000da"),
            (id_b, "00000000-0000-4000-8000-0000000000db"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let paths_a = write_paths(dir_a.path(), &root, &snap1);
        let paths_b = write_paths(dir_b.path(), &root, &snap1);

        let knobs = KeepaliveConfig {
            interval: Duration::from_millis(50),
            degraded_misses: 2,
            gone_misses: 4,
        };

        // B first (no static peers), then A static-dialing B.
        let (mut tap_b, sup_b) = start_tapped(config(&paths_b, knobs, vec![])).await;
        let b_hints = sup_b.bound_sockets();
        let token_b = CancellationToken::new();
        let run_b = tokio::spawn(sup_b.run(token_b.clone()));

        let (mut tap_a, sup_a) = start_tapped(config(
            &paths_a,
            knobs,
            vec![StaticPeer {
                id: id_b,
                relay_url: None,
                hints: b_hints,
            }],
        ))
        .await;
        let token_a = CancellationToken::new();
        let run_a = tokio::spawn(sup_a.run(token_a.clone()));

        await_tap(
            &mut tap_a,
            "a: presence up for b",
            |e| matches!(e, TapEvent::Presence { peer, to, .. } if *peer == id_b && to == "up"),
        )
        .await;
        await_tap(
            &mut tap_b,
            "b: presence up for a",
            |e| matches!(e, TapEvent::Presence { peer, to, .. } if *peer == id_a && to == "up"),
        )
        .await;

        // Sustained Up across many keepalive intervals proves pings AND pongs
        // flow both ways (a broken keepalive would degrade within 2).
        tokio::time::sleep(Duration::from_millis(400)).await;
        for (tap, name) in [(&mut tap_a, "a"), (&mut tap_b, "b")] {
            while let Ok(ev) = tap.try_recv() {
                assert!(
                    !matches!(&ev, TapEvent::Presence { to, .. } if to != "up"),
                    "{name} lost presence under a healthy keepalive: {ev:?}"
                );
                assert!(
                    !matches!(ev, TapEvent::Closed { .. }),
                    "{name} lost a connection under a healthy keepalive: {ev:?}"
                );
            }
        }

        // Graceful shutdown of B: its side reports local_shutdown; A observes
        // the peer's (0, "shutdown") close — cause carried, fast (H8).
        token_b.cancel();
        run_b.await.unwrap();
        await_tap(&mut tap_b, "b: local_shutdown close", |e| {
            matches!(
                e,
                TapEvent::Closed { peer, reason } if *peer == id_a && reason == "local_shutdown"
            )
        })
        .await;
        let closed_on_a = await_tap(
            &mut tap_a,
            "a: peer_closed(shutdown)",
            |e| matches!(e, TapEvent::Closed { peer, .. } if *peer == id_b),
        )
        .await;
        assert!(
            matches!(
                &closed_on_a,
                TapEvent::Closed { reason, .. }
                    if reason == "peer_closed(code=0, reason=\"shutdown\")"
            ),
            "graceful close carries code AND reason: {closed_on_a:?}"
        );
        await_tap(
            &mut tap_a,
            "a: presence gone for b",
            |e| matches!(e, TapEvent::Presence { peer, to, .. } if *peer == id_b && to == "gone"),
        )
        .await;

        token_a.cancel();
        tokio::time::timeout(PATIENCE, run_a)
            .await
            .unwrap()
            .unwrap();
    }

    type CloseRecord = Vec<(u32, Vec<u8>)>;

    /// A `MeshConn` stub for the deterministic core tests: records `close`
    /// calls; all IO pends or errs (the per-conn tasks exit or park — the
    /// core under test never awaits them). `metrics` is what `path()`
    /// reports (default: `PathMetrics::default()`).
    #[derive(Clone)]
    struct StubConn {
        peer: MeshId,
        alpn: Vec<u8>,
        closes: Arc<std::sync::Mutex<CloseRecord>>,
        metrics: PathMetrics,
    }

    impl StubConn {
        fn new(peer: MeshId) -> Self {
            Self {
                peer,
                alpn: PRESENCE_ALPN.to_vec(),
                closes: Arc::new(std::sync::Mutex::new(Vec::new())),
                metrics: PathMetrics::default(),
            }
        }
        fn with_metrics(peer: MeshId, metrics: PathMetrics) -> Self {
            Self {
                metrics,
                ..Self::new(peer)
            }
        }
        fn with_alpn(peer: MeshId, alpn: &[u8]) -> Self {
            Self {
                alpn: alpn.to_vec(),
                ..Self::new(peer)
            }
        }
        fn closes(&self) -> Vec<(u32, Vec<u8>)> {
            self.closes.lock().unwrap().clone()
        }
    }

    #[async_trait::async_trait]
    impl MeshConn for StubConn {
        fn peer_id(&self) -> MeshId {
            self.peer
        }
        fn alpn(&self) -> Vec<u8> {
            self.alpn.clone()
        }
        fn path(&self) -> PathMetrics {
            self.metrics.clone()
        }
        fn rx_datagrams(&self) -> u64 {
            0
        }
        async fn open_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            Err(MeshError::Stream("stub".into()))
        }
        async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            std::future::pending().await
        }
        fn close(&self, code: u32, reason: &[u8]) {
            self.closes.lock().unwrap().push((code, reason.to_vec()));
        }
        async fn closed(&self) -> CloseCause {
            std::future::pending().await
        }
    }

    /// The sweep-race property, deterministically (no timers, no run loop):
    /// the production step methods ARE the test surface.
    #[tokio::test]
    async fn sweep_every_tick_closes_conns_the_install_missed() {
        let sk_a = random_secret();
        let (id_a, id_d) = (
            *sk_a.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_a, "00000000-0000-4000-8000-0000000000da"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let snap2 = snapshot_bytes(
            &root,
            2,
            &members,
            &["00000000-0000-4000-8000-0000000000dd"],
        );

        let authorized = Arc::new(RwLock::new(set_from(&snap1, &root.root_public_sec1())));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk_a,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let (tx, _rx) = mpsc::channel(64);
        let mut core = SupervisorCore {
            transport,
            registrar: Registrar::detached(),
            authorized: authorized.clone(),
            root_pub: root.root_public_sec1(),
            policy: VerifierPolicy::AllowDevSoftware,
            keepalive: inert_keepalive(),
            static_peers: vec![],
            local_id: id_a,
            directory: BTreeMap::new(),
            coord: None,
            coord_clients: HashMap::new(),
            static_coordinator_ids: HashSet::new(),
            lapse_reported: LapseReported::default(),
            services: vec![],
            poll_interval: Duration::from_millis(50),
            coord_shutdown: None,
            installed: Arc::new(RwLock::new(InstalledSnapshot::default())),
            ceiling: Arc::new(RwLock::new(RelayCeiling::default())),
            relay_selection: None,
            relay_ops: mpsc::unbounded_channel().0,
            relay_transport_bound: false,
            relay_map_belief: vec![],
            relay_auth: None,
            relay_auth_bound: None,
            last_rebind_at: 0,
            managed_suffixes: vec![],
            relay_health: HashMap::new(),
            forced_refresh_at: HashMap::new(),
            entitlement_refresh: None,
            stripped_hint_warned: HashSet::new(),
            rejection_throttle: Mutex::new(RejectionThrottle::default()),
            events: None,
            stoa_handler: None,
            inference_handler: None,
            ssh_handler: None,
            ssh_agent_handler: None,
            agent_slots: HashMap::new(),
            inference_rooms: Default::default(),
            agent_dial_flights: AgentDialFlights::default(),
            capability_key: None,
            capability_key_path: PathBuf::new(),
            registry: HashMap::new(),
            last_presence: HashMap::new(),
            coordinator_sessions: HashSet::new(),
            redial: HashMap::new(),
            last_snapshot_bytes: Some(snap1.clone()),
            reevaluate_refused: Mutex::new(None),
            snapshot_floor: 0,
            keep_installs: None,
            next_conn_id: 1,
            tx,
            tasks: JoinSet::new(),
            tap: None,
            serving_started: Arc::default(),
        };

        // Registered while authorized: survives (the re-check passes).
        let before = StubConn::new(id_d);
        core.register_stub(Arc::new(before.clone()), Direction::TheyDialed);
        assert!(before.closes().is_empty());

        // The revoking install: the SAME tick's sweep closes it (2, revoked).
        core.on_tick(Some(snap2.clone()), now_unix());
        assert_eq!(before.closes(), vec![(2, b"revoked".to_vec())]);
        assert!(!core.registry.contains_key(&id_d));

        // The race window made flesh: a connection admitted against the old
        // set lands in the registry AFTER the install (bypassing register's
        // re-check by inserting directly). A change-triggered-only sweep
        // would never see it — the EVERY-TICK sweep on an UNCHANGED file
        // closes it.
        let raced = StubConn::new(id_d);
        let machine = ConnMachine::new(core.thresholds());
        core.registry.entry(id_d).or_default().push(SupervisedConn {
            id: 999,
            conn: Held::Usable(Arc::new(raced.clone())),
            direction: Direction::TheyDialed,
            kind: ConnKind::Presence,
            machine,
            admitted_services: Vec::new(),
            served_keys: Vec::new(),
            seat_closing: CancellationToken::new(),
            last_rtt: None,
        });
        core.on_tick(Some(snap2.clone()), now_unix()); // unchanged bytes: NO install path
        assert_eq!(raced.closes(), vec![(2, b"revoked".to_vec())]);
        assert!(!core.registry.contains_key(&id_d));

        // The register-time re-check also kills a post-revocation insert
        // immediately (defense in depth; the sweep stays load-bearing).
        let after = StubConn::new(id_d);
        core.register_stub(Arc::new(after.clone()), Direction::WeDialed);
        assert_eq!(after.closes(), vec![(2, b"revoked".to_vec())]);

        // Rollback refusal: replaying the stale epoch-1 snapshot neither
        // installs nor un-revokes.
        core.on_tick(Some(snap1), now_unix());
        let epoch = authorized
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .epoch();
        assert_eq!(epoch, 2, "install-iff-greater held");
    }

    // ---- byzantion/5.3: the seat-side relay ceiling ----

    /// The ceiling sweep clause, deterministically (the sweep-race idiom):
    /// the predicate keys on the SELECTED path — Relay/Mixed with an
    /// out-of-ceiling `relay_url` terminates (5, relay-deauthorized); an
    /// in-ceiling relay path, a Direct path with a merely-present relay
    /// URL, and an Unknown (unmeasured) path all survive.
    #[tokio::test]
    async fn relay_sweep_keys_on_the_selected_path() {
        use proxenos_ipc::PathKind;

        let sk_a = random_secret();
        let (id_a, id_p) = (
            *sk_a.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_a, "00000000-0000-4000-8000-0000000000da"),
            (id_p, "00000000-0000-4000-8000-0000000000d3"),
        ];
        let snap =
            snapshot_bytes_with_relays(&root, 1, &members, &[("fsn1", "https://127.0.0.1:9092")]);

        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk_a,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let (tx, _rx) = mpsc::channel(64);
        let mut core = SupervisorCore {
            transport,
            registrar: Registrar::detached(),
            authorized,
            root_pub: root.root_public_sec1(),
            policy: VerifierPolicy::AllowDevSoftware,
            keepalive: inert_keepalive(),
            static_peers: vec![],
            local_id: id_a,
            directory: BTreeMap::new(),
            coord: None,
            coord_clients: HashMap::new(),
            static_coordinator_ids: HashSet::new(),
            lapse_reported: LapseReported::default(),
            services: vec![],
            poll_interval: Duration::from_millis(50),
            coord_shutdown: None,
            installed: Arc::new(RwLock::new(InstalledSnapshot::default())),
            ceiling: Arc::new(RwLock::new(RelayCeiling::default())),
            relay_selection: None,
            relay_ops: mpsc::unbounded_channel().0,
            relay_transport_bound: false,
            relay_map_belief: vec![],
            relay_auth: None,
            relay_auth_bound: None,
            last_rebind_at: 0,
            managed_suffixes: vec![],
            relay_health: HashMap::new(),
            forced_refresh_at: HashMap::new(),
            entitlement_refresh: None,
            stripped_hint_warned: HashSet::new(),
            rejection_throttle: Mutex::new(RejectionThrottle::default()),
            events: None,
            stoa_handler: None,
            inference_handler: None,
            ssh_handler: None,
            ssh_agent_handler: None,
            agent_slots: HashMap::new(),
            inference_rooms: Default::default(),
            agent_dial_flights: AgentDialFlights::default(),
            capability_key: None,
            capability_key_path: PathBuf::new(),
            registry: HashMap::new(),
            last_presence: HashMap::new(),
            coordinator_sessions: HashSet::new(),
            redial: HashMap::new(),
            last_snapshot_bytes: None,
            reevaluate_refused: Mutex::new(None),
            snapshot_floor: 0,
            keep_installs: None,
            next_conn_id: 1,
            tx,
            tasks: JoinSet::new(),
            tap: None,
            serving_started: Arc::default(),
        };
        // The install activates the ceiling (epoch 1, effective = fsn1).
        core.on_tick(Some(snap.clone()), now_unix());
        assert!(
            core.ceiling
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .active()
        );

        let metrics = |kind: PathKind, url: Option<&str>| PathMetrics {
            path_kind: kind,
            rtt_ms: Some(1.0),
            relay_url: url.map(str::to_string),
            path_changes: 0,
        };
        // Selected relay path on a de-authorized relay: terminates.
        let selected_bad = StubConn::with_metrics(
            id_p,
            metrics(PathKind::Relay, Some("https://127.0.0.1:9777")),
        );
        // Relay path homed on the AUTHORIZED relay (trailing-slash form —
        // parsed equality, never raw strings): survives.
        let selected_ok = StubConn::with_metrics(
            id_p,
            metrics(PathKind::Relay, Some("https://127.0.0.1:9092/")),
        );
        // Direct SELECTED path with a merely-present (unselected) relay
        // path's URL in the snapshot: survives — presence is not selection.
        let direct_stray = StubConn::with_metrics(
            id_p,
            metrics(PathKind::Direct, Some("https://127.0.0.1:9777")),
        );
        // Unmeasured: never terminates on a guess.
        let unknown = StubConn::with_metrics(
            id_p,
            metrics(PathKind::Unknown, Some("https://127.0.0.1:9777")),
        );
        // The no-selection Mixed shape with an out-of-ceiling relay in the
        // list: fails closed toward terminate.
        let mixed_bad = StubConn::with_metrics(
            id_p,
            metrics(PathKind::Mixed, Some("https://127.0.0.1:9777")),
        );
        for stub in [
            &selected_bad,
            &selected_ok,
            &direct_stray,
            &unknown,
            &mixed_bad,
        ] {
            core.register_stub(Arc::new(stub.clone()), Direction::TheyDialed);
        }

        // The unchanged file dedups the install; the EVERY-TICK sweep runs
        // the clause.
        core.on_tick(Some(snap), now_unix());
        assert_eq!(
            selected_bad.closes(),
            vec![(5, b"relay-deauthorized".to_vec())],
            "selected de-authorized relay path terminates"
        );
        assert_eq!(
            mixed_bad.closes(),
            vec![(5, b"relay-deauthorized".to_vec())],
            "the no-selection Mixed shape fails closed"
        );
        for (name, stub) in [
            ("in-ceiling relay", &selected_ok),
            ("direct with a stray relay url", &direct_stray),
            ("unknown", &unknown),
        ] {
            assert!(stub.closes().is_empty(), "{name} must survive the sweep");
        }
        assert_eq!(
            core.registry.get(&id_p).map(|c| c.len()),
            Some(3),
            "exactly the two out-of-ceiling conns left the registry"
        );
    }

    /// byzantion/5.3 boot order: the install runs BEFORE bind, so the bind
    /// posture derives from the installed ceiling — the effective set
    /// (narrowed by `relay_selection`) when installed, config `relay_urls`
    /// only in the epoch-0 bootstrap window, and the signed LAN-only
    /// snapshot binds relay-less (`Disabled`) with config ignored.
    #[tokio::test]
    async fn boot_install_before_bind_sets_the_relay_posture() {
        let root = MeshRoot::generate();
        let bootstrap_url = "https://127.0.0.1:9091".to_string();

        // (a) Installed, relay-bearing, selection narrows: posture = the
        // selected slice of the ceiling; config relay_urls ignored.
        let dir = custody_tempdir();
        let id = load_or_create_transport_key(&dir.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        let snap = snapshot_bytes_with_relays(
            &root,
            1,
            &[(id, "00000000-0000-4000-8000-0000000000da")],
            &[
                ("fsn1", "https://127.0.0.1:9092"),
                ("hel1", "https://127.0.0.1:9093"),
            ],
        );
        let paths = write_paths(dir.path(), &root, &snap);
        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.relay_urls = vec![bootstrap_url.clone()];
        cfg.relay_selection = Some(vec!["hel1".into()]);
        let sup = MeshSupervisor::start(cfg).await.unwrap();
        assert!(sup.core.relay_transport_bound, "a relay posture bound");
        assert_eq!(
            sup.core.relay_map_belief,
            vec!["https://127.0.0.1:9093".parse::<RelayUrl>().unwrap()],
            "the posture is the SELECTED ceiling slice, never config"
        );
        {
            let c = sup
                .core
                .ceiling
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            assert_eq!(c.epoch, 1);
            assert_eq!(
                c.self_relay_url().as_deref(),
                Some("https://127.0.0.1:9093"),
                "self-publish derives from the effective set"
            );
        }
        drop(sup);

        // (b) Installed LAN-only (empty relay set): binds relay-less even
        // with config relays present — the signed posture wins.
        let dir = custody_tempdir();
        let id = load_or_create_transport_key(&dir.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        let snap = snapshot_bytes(
            &root,
            1,
            &[(id, "00000000-0000-4000-8000-0000000000da")],
            &[],
        );
        let paths = write_paths(dir.path(), &root, &snap);
        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.relay_urls = vec![bootstrap_url.clone()];
        let sup = MeshSupervisor::start(cfg).await.unwrap();
        assert!(
            !sup.core.relay_transport_bound,
            "LAN-only binds Disabled; config relay_urls are ignored"
        );
        assert!(sup.core.relay_map_belief.is_empty());
        assert_eq!(
            sup.core
                .ceiling
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .self_relay_url(),
            None,
            "LAN-only publishes no relay"
        );
        drop(sup);

        // (c) No snapshot: the epoch-0 bootstrap window honors config.
        let dir = custody_tempdir();
        let paths = Paths {
            root_pub: dir.path().join("root-pub.sec1"),
            snapshot: dir.path().join("absent.bin"),
            key: dir.path().join("mesh/transport.key"),
        };
        std::fs::write(&paths.root_pub, root.root_public_sec1()).unwrap();
        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.relay_urls = vec![bootstrap_url.clone()];
        let sup = MeshSupervisor::start(cfg).await.unwrap();
        assert!(sup.core.relay_transport_bound);
        assert_eq!(
            sup.core.relay_map_belief,
            vec![bootstrap_url.parse::<RelayUrl>().unwrap()],
            "the bootstrap window binds from config"
        );
        let c = sup
            .core
            .ceiling
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        assert_eq!(c.epoch, 0, "nothing installed");
        assert_eq!(
            c.self_relay_url().as_deref(),
            Some(bootstrap_url.as_str()),
            "bootstrap self-publish is the first config relay"
        );
    }

    /// The live reconcile, deterministically over the core's step methods:
    /// the first post-bootstrap install drops the out-of-ceiling bootstrap
    /// relay and inserts the authorized one (ordered ops, removes first);
    /// a ceiling emptied at an epoch advance removes everything (the n→0
    /// half); and an endpoint bound relay-less STAGES a 0→n growth (no
    /// ops — the recorded rebind floor).
    #[tokio::test]
    async fn ceiling_reconcile_diffs_the_live_map_and_stages_under_disabled() {
        let root = MeshRoot::generate();
        let bootstrap: RelayUrl = "https://127.0.0.1:9091".parse().unwrap();
        let fsn1: RelayUrl = "https://127.0.0.1:9092".parse().unwrap();

        // Bootstrap-bound seat (config relay, no snapshot yet).
        let dir = custody_tempdir();
        let id = load_or_create_transport_key(&dir.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        let paths = Paths {
            root_pub: dir.path().join("root-pub.sec1"),
            snapshot: dir.path().join("absent.bin"),
            key: dir.path().join("mesh/transport.key"),
        };
        std::fs::write(&paths.root_pub, root.root_public_sec1()).unwrap();
        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.relay_urls = vec![bootstrap.to_string()];
        let (mut tap, mut sup) = start_tapped(cfg).await;
        assert!(sup.core.relay_transport_bound);

        // The first install: bootstrap out, authorized in — one reconcile.
        let snap1 = snapshot_bytes_with_relays(
            &root,
            1,
            &[(id, "00000000-0000-4000-8000-0000000000da")],
            &[("fsn1", "https://127.0.0.1:9092")],
        );
        sup.core.on_tick(Some(snap1), now_unix());
        await_tap(&mut tap, "epoch-1 install", |e| {
            matches!(e, TapEvent::SnapshotInstalled { epoch: 1, .. })
        })
        .await;
        let reconciled = await_tap(&mut tap, "reconcile", |e| {
            matches!(e, TapEvent::RelayReconciled { .. })
        })
        .await;
        assert_eq!(
            reconciled,
            TapEvent::RelayReconciled {
                added: vec![fsn1.to_string()],
                removed: vec![bootstrap.to_string()],
            }
        );
        // The seam ops, in order: removes first, then inserts.
        match sup.relay_ops_rx.try_recv() {
            Ok(RelayOp::Remove(url)) => assert_eq!(url, bootstrap),
            other => panic!("expected Remove(bootstrap) first, got {other:?}"),
        }
        match sup.relay_ops_rx.try_recv() {
            Ok(RelayOp::Insert { url, auth_token }) => {
                assert_eq!(url, fsn1);
                assert_eq!(auth_token, None, "no voucher cached: the insert is bare");
            }
            other => panic!("expected Insert(fsn1) second, got {other:?}"),
        }
        assert!(sup.relay_ops_rx.try_recv().is_err(), "exactly two ops");
        assert_eq!(sup.core.relay_map_belief, vec![fsn1.clone()]);

        // Epoch 2 empties the ceiling: everything removed live (the relay
        // TRANSPORT remains until rebind — the WARN-logged remnant).
        let snap2 = snapshot_bytes(
            &root,
            2,
            &[(id, "00000000-0000-4000-8000-0000000000da")],
            &[],
        );
        sup.core.on_tick(Some(snap2), now_unix());
        let reconciled = await_tap(&mut tap, "n->0 reconcile", |e| {
            matches!(e, TapEvent::RelayReconciled { .. })
        })
        .await;
        assert_eq!(
            reconciled,
            TapEvent::RelayReconciled {
                added: vec![],
                removed: vec![fsn1.to_string()],
            }
        );
        match sup.relay_ops_rx.try_recv() {
            Ok(RelayOp::Remove(url)) => assert_eq!(url, fsn1),
            other => panic!("expected Remove(fsn1), got {:?}", other.is_ok()),
        }
        assert!(sup.core.relay_map_belief.is_empty());
        drop(sup);

        // The 0→n floor: a relay-less-bound endpoint stages the growth —
        // no reconcile tap, no ops, belief stays empty.
        let dir = custody_tempdir();
        let id = load_or_create_transport_key(&dir.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        let paths = Paths {
            root_pub: dir.path().join("root-pub.sec1"),
            snapshot: dir.path().join("absent.bin"),
            key: dir.path().join("mesh/transport.key"),
        };
        std::fs::write(&paths.root_pub, root.root_public_sec1()).unwrap();
        let cfg = config(&paths, inert_keepalive(), vec![]);
        let (mut tap, mut sup) = start_tapped(cfg).await;
        assert!(!sup.core.relay_transport_bound);
        let snap1 = snapshot_bytes_with_relays(
            &root,
            1,
            &[(id, "00000000-0000-4000-8000-0000000000da")],
            &[("fsn1", "https://127.0.0.1:9092")],
        );
        sup.core.on_tick(Some(snap1), now_unix());
        await_tap(&mut tap, "epoch-1 install (staged arm)", |e| {
            matches!(e, TapEvent::SnapshotInstalled { epoch: 1, .. })
        })
        .await;
        assert!(
            sup.relay_ops_rx.try_recv().is_err(),
            "0→n under Disabled stages: no live ops"
        );
        while let Ok(ev) = tap.try_recv() {
            assert!(
                !matches!(ev, TapEvent::RelayReconciled { .. }),
                "0→n under Disabled must not reconcile: {ev:?}"
            );
        }
        assert!(sup.core.relay_map_belief.is_empty());
        assert!(
            sup.core
                .ceiling
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .active(),
            "the ceiling itself IS installed — only the map change staged"
        );
    }

    /// **The ratchet-cycle test** (byzantion/10.5a, contract resolution 2 —
    /// ADR 0028 decision 7 names this arm by hand).
    ///
    /// Expiry at a hosted relay is enforced per-SLOT, not per-connection: a
    /// live iroh connection never re-presents its auth token, so the slot's
    /// entitlement horizon only advances when a connection is admitted
    /// afresh. A voucher refresh must therefore CYCLE the managed relay —
    /// Remove, then Insert with the new token — and the ordering is the whole
    /// mechanism: a bare replacing insert would leave the horizon un-ratcheted
    /// and the relay would sweep a healthy paying mesh at validity + slack.
    ///
    /// That failure is silent. It does not raise an error anywhere; it
    /// surfaces days later as a paying customer being disconnected. Hence a
    /// deterministic guard on the exact op sequence.
    #[tokio::test]
    async fn a_voucher_refresh_cycles_managed_relays_remove_then_insert() {
        let root = MeshRoot::generate();
        let managed: RelayUrl = "https://fsn1.relay.proxenos.test".parse().unwrap();
        let byo: RelayUrl = "https://byo.example.org".parse().unwrap();

        let dir = custody_tempdir();
        let paths = Paths {
            root_pub: dir.path().join("root-pub.sec1"),
            snapshot: dir.path().join("absent.bin"),
            key: dir.path().join("mesh/transport.key"),
        };
        std::fs::write(&paths.root_pub, root.root_public_sec1()).unwrap();
        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.relay_urls = vec![managed.to_string(), byo.to_string()];
        cfg.managed_relay_suffixes = vec!["relay.proxenos.test".to_string()];
        let (_tap, mut sup) = start_tapped(cfg).await;
        assert!(sup.core.relay_transport_bound);
        assert_eq!(sup.core.relay_auth, None, "no voucher cached at start");

        // The refresh lands.
        sup.core.set_relay_auth(Some("voucher-1".into()));

        // EXACTLY Remove-then-Insert, for the managed relay ONLY.
        match sup.relay_ops_rx.try_recv() {
            Ok(RelayOp::Remove(url)) => assert_eq!(url, managed),
            other => panic!("expected Remove(managed) first, got {other:?}"),
        }
        match sup.relay_ops_rx.try_recv() {
            Ok(RelayOp::Insert { url, auth_token }) => {
                assert_eq!(url, managed);
                assert_eq!(
                    auth_token.as_deref(),
                    Some("voucher-1"),
                    "the re-insert carries the new credential — that IS the ratchet feed"
                );
            }
            other => panic!("expected Insert(managed) second, got {other:?}"),
        }
        assert!(
            sup.relay_ops_rx.try_recv().is_err(),
            "the BYO relay is never cycled and never sees the voucher"
        );

        // A second refresh with the SAME token is a no-op: cycling on every
        // pass would drop a healthy connection daily for nothing.
        sup.core.set_relay_auth(Some("voucher-1".into()));
        assert!(sup.relay_ops_rx.try_recv().is_err(), "idempotent");

        // A rotated token cycles again.
        sup.core.set_relay_auth(Some("voucher-2".into()));
        assert!(matches!(
            sup.relay_ops_rx.try_recv(),
            Ok(RelayOp::Remove(url)) if url == managed
        ));
        assert!(matches!(
            sup.relay_ops_rx.try_recv(),
            Ok(RelayOp::Insert { auth_token, .. }) if auth_token.as_deref() == Some("voucher-2")
        ));

        // CLEARING the credential still cycles: otherwise the seat keeps
        // transiting on a connection authenticated by a voucher it no longer
        // holds, which is exactly the state the relay's sweep exists to end.
        sup.core.set_relay_auth(None);
        assert!(matches!(
            sup.relay_ops_rx.try_recv(),
            Ok(RelayOp::Remove(url)) if url == managed
        ));
        assert!(matches!(
            sup.relay_ops_rx.try_recv(),
            Ok(RelayOp::Insert {
                auth_token: None,
                ..
            })
        ));
    }

    /// The voucher-refresh rebind trigger (byzantion/10.5a as-built): a
    /// GATED managed relay plus a credential the live endpoint was not bound
    /// with enqueue exactly one `RelayOp::Rebind` — after the cycle, on the
    /// same ordered queue — and the trigger stays quiet on every other
    /// combination (healthy relays, an already-bound credential, the rate
    /// limiter's window).
    #[tokio::test]
    async fn a_gated_managed_relay_and_a_fresh_credential_rebind_the_endpoint() {
        let root = MeshRoot::generate();
        let managed: RelayUrl = "https://fsn1.relay.proxenos.test".parse().unwrap();

        let dir = custody_tempdir();
        let paths = Paths {
            root_pub: dir.path().join("root-pub.sec1"),
            snapshot: dir.path().join("absent.bin"),
            key: dir.path().join("mesh/transport.key"),
        };
        std::fs::write(&paths.root_pub, root.root_public_sec1()).unwrap();
        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.relay_urls = vec![managed.to_string()];
        cfg.managed_relay_suffixes = vec!["relay.proxenos.test".to_string()];
        let (_tap, mut sup) = start_tapped(cfg).await;

        let wrapped = |reason: &str| {
            Some(format!(
                "connection failed (The relay denied our authentication ({reason}))"
            ))
        };

        // The relay denies (no voucher yet). No credential differs from
        // `None` bound-at-start, so the fold alone must NOT rebind.
        sup.core.sample_relay_health(
            vec![(
                managed.clone(),
                false,
                wrapped("entitlement: missing voucher"),
            )],
            1_000,
        );
        assert!(
            sup.relay_ops_rx.try_recv().is_err(),
            "a gate with no fresh credential has nothing to rebind FOR"
        );

        // The refresh lands: the cycle, THEN the rebind, in queue order.
        sup.core.set_relay_auth(Some("voucher-1".into()));
        assert!(matches!(
            sup.relay_ops_rx.try_recv(),
            Ok(RelayOp::Remove(url)) if url == managed
        ));
        assert!(matches!(
            sup.relay_ops_rx.try_recv(),
            Ok(RelayOp::Insert { .. })
        ));
        match sup.relay_ops_rx.try_recv() {
            Ok(RelayOp::Rebind {
                urls,
                token,
                suffixes,
            }) => {
                assert_eq!(urls, vec![managed.to_string()]);
                assert_eq!(token.as_deref(), Some("voucher-1"));
                assert_eq!(suffixes, vec!["relay.proxenos.test".to_string()]);
            }
            other => panic!("expected Rebind third, got {other:?}"),
        }

        // Completion moves the bound credential; a rotated token while STILL
        // gated cycles again but sits out the rebind rate window.
        sup.core.on_event(Event::RelayRebound {
            token: Some("voucher-1".into()),
            relay_bound: true,
            ok: true,
        });
        assert_eq!(sup.core.relay_auth_bound.as_deref(), Some("voucher-1"));
        sup.core.set_relay_auth(Some("voucher-2".into()));
        assert!(matches!(
            sup.relay_ops_rx.try_recv(),
            Ok(RelayOp::Remove(_))
        ));
        assert!(matches!(
            sup.relay_ops_rx.try_recv(),
            Ok(RelayOp::Insert { .. })
        ));
        assert!(
            sup.relay_ops_rx.try_recv().is_err(),
            "the rate limiter must keep a credential loop from flapping the endpoint"
        );

        // Outside the window, a HEALTHY relay still never rebinds: nothing
        // is refusing us, so dropping every live connection would be pure
        // damage. (This is the arm that keeps the daily refresh disruption-free.)
        sup.core.last_rebind_at = 0;
        sup.core
            .sample_relay_health(vec![(managed.clone(), true, None)], 2_000);
        sup.core.set_relay_auth(Some("voucher-3".into()));
        assert!(matches!(
            sup.relay_ops_rx.try_recv(),
            Ok(RelayOp::Remove(_))
        ));
        assert!(matches!(
            sup.relay_ops_rx.try_recv(),
            Ok(RelayOp::Insert { .. })
        ));
        assert!(
            sup.relay_ops_rx.try_recv().is_err(),
            "a healthy daily refresh must never drop live connections"
        );

        // A FAILED rebind leaves the difference standing (retry material).
        sup.core.on_event(Event::RelayRebound {
            token: Some("voucher-3".into()),
            relay_bound: true,
            ok: false,
        });
        assert_eq!(
            sup.core.relay_auth_bound.as_deref(),
            Some("voucher-1"),
            "failure must not pretend the fresh credential was presented"
        );

        // The other entry to the state: the gate OBSERVED while the fresh
        // credential already sits cached — the long-uptime reconnect case.
        sup.core.last_rebind_at = 0;
        sup.core.sample_relay_health(
            vec![(
                managed.clone(),
                false,
                wrapped("entitlement: voucher expired"),
            )],
            3_000,
        );
        match sup.relay_ops_rx.try_recv() {
            Ok(RelayOp::Rebind { token, .. }) => {
                assert_eq!(token.as_deref(), Some("voucher-3"));
            }
            other => panic!("expected the fold-path Rebind, got {other:?}"),
        }
    }

    /// byzantion/10 audit P20: `relay_health` is insert-only history, so a
    /// `gated` row outlives the relay it describes. Scanning it as POSTURE
    /// meant that narrowing `relay_selection` or de-authorizing a region while
    /// that relay was gated left the trigger armed for the process lifetime —
    /// and every daily voucher rotation then dropped every live QUIC
    /// connection (presence, stoa, in-flight mesh inference) on a seat where
    /// nothing was refusing anything.
    ///
    /// Two arms, and the second is why the predicate is the fix rather than
    /// the prune: `RelayOp::Remove` drains on a separate task, so the same
    /// tick's `home_relay_status()` can re-insert a departing relay's row
    /// straight after the prune deleted it.
    #[tokio::test]
    async fn a_de_authorized_relays_stale_gate_no_longer_arms_the_rebind_trigger() {
        let root = MeshRoot::generate();
        let a: RelayUrl = "https://fsn1.relay.proxenos.test".parse().unwrap();
        let b: RelayUrl = "https://hel1.relay.proxenos.test".parse().unwrap();

        let dir = custody_tempdir();
        let paths = Paths {
            root_pub: dir.path().join("root-pub.sec1"),
            snapshot: dir.path().join("absent.bin"),
            key: dir.path().join("mesh/transport.key"),
        };
        std::fs::write(&paths.root_pub, root.root_public_sec1()).unwrap();
        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.relay_urls = vec![a.to_string(), b.to_string()];
        cfg.managed_relay_suffixes = vec!["relay.proxenos.test".to_string()];
        // H7's channel must exist, or `force_entitlement_refresh` returns
        // before it ever stamps `forced_refresh_at` and the prune's second
        // line would be asserted against a map that is empty either way.
        let (forced_tx, mut forced_rx) = mpsc::channel(1);
        cfg.entitlement_refresh = Some(forced_tx);
        let (_tap, mut sup) = start_tapped(cfg).await;
        assert!(sup.core.relay_transport_bound);
        assert_eq!(sup.core.relay_map_belief, vec![a.clone(), b.clone()]);

        let wrapped = |reason: &str| {
            Some(format!(
                "connection failed (The relay denied our authentication ({reason}))"
            ))
        };
        let id_self = sup.core.local_id;

        // Epoch 1 authorizes both — the belief already matches, so nothing
        // is enqueued.
        let snap1 = snapshot_bytes_with_relays(
            &root,
            1,
            &[(id_self, "00000000-0000-4000-8000-00000000d5e1")],
            &[("fsn1", a.as_str()), ("hel1", b.as_str())],
        );
        assert!(matches!(
            sup.core
                .try_install(&snap1, SnapshotSource::File, now_unix()),
            InstallDisposition::Installed { epoch: 1 }
        ));
        assert!(sup.relay_ops_rx.try_recv().is_err());

        // A healthy, B gated.
        sup.core.sample_relay_health(
            vec![
                (a.clone(), true, None),
                (b.clone(), false, wrapped("entitlement: voucher expired")),
            ],
            1_000,
        );
        assert!(sup.core.relay_health[&b].gated);
        assert!(sup.core.forced_refresh_at.contains_key(&b));
        assert!(forced_rx.try_recv().is_ok(), "H7 nudged once");
        assert!(
            sup.relay_ops_rx.try_recv().is_err(),
            "no credential differs yet"
        );

        // Epoch 2 de-authorizes B.
        let snap2 = snapshot_bytes_with_relays(
            &root,
            2,
            &[(id_self, "00000000-0000-4000-8000-00000000d5e1")],
            &[("fsn1", a.as_str())],
        );
        assert!(matches!(
            sup.core
                .try_install(&snap2, SnapshotSource::File, now_unix()),
            InstallDisposition::Installed { epoch: 2 }
        ));
        assert!(matches!(
            sup.relay_ops_rx.try_recv(),
            Ok(RelayOp::Remove(url)) if url == b
        ));
        assert!(sup.relay_ops_rx.try_recv().is_err());
        assert_eq!(sup.core.relay_map_belief, vec![a.clone()]);
        assert!(!sup.core.relay_health.contains_key(&b), "health pruned");
        assert!(
            !sup.core.forced_refresh_at.contains_key(&b),
            "forced-refresh stamp pruned"
        );

        // ARM 1 — the daily rotation. Two ops, never a third.
        sup.core.last_rebind_at = 0;
        sup.core.set_relay_auth(Some("voucher-1".into()));
        assert!(matches!(
            sup.relay_ops_rx.try_recv(),
            Ok(RelayOp::Remove(url)) if url == a
        ));
        assert!(matches!(
            sup.relay_ops_rx.try_recv(),
            Ok(RelayOp::Insert { url, auth_token: Some(t), .. }) if url == a && t == "voucher-1"
        ));
        assert!(
            sup.relay_ops_rx.try_recv().is_err(),
            "a relay that left the live map must not rebind the endpoint on \
             every rotation"
        );

        // ARM 2 — the prune's own race. B is sampled again (iroh has not
        // finished removing it), re-inserting the row the prune deleted. Only
        // the belief-scoped predicate covers this; a prune-only fix does not.
        sup.core.last_rebind_at = 0;
        sup.core.sample_relay_health(
            vec![
                (a.clone(), true, None),
                (b.clone(), false, wrapped("entitlement: voucher expired")),
            ],
            2_000,
        );
        assert!(
            sup.relay_ops_rx.try_recv().is_err(),
            "a resurrected row for a departed relay is still not posture"
        );
        sup.core.set_relay_auth(Some("voucher-2".into()));
        assert!(matches!(
            sup.relay_ops_rx.try_recv(),
            Ok(RelayOp::Remove(_))
        ));
        assert!(matches!(
            sup.relay_ops_rx.try_recv(),
            Ok(RelayOp::Insert { .. })
        ));
        assert!(sup.relay_ops_rx.try_recv().is_err());
    }

    /// The health fold (byzantion/10.5a) over injected relay states — the
    /// deny grammar is frozen (ledger 7), so classification is table-driven.
    #[tokio::test]
    async fn relay_health_folds_the_deny_grammar_from_injected_reasons() {
        let root = MeshRoot::generate();
        let managed: RelayUrl = "https://fsn1.relay.proxenos.test".parse().unwrap();
        let dir = custody_tempdir();
        let paths = Paths {
            root_pub: dir.path().join("root-pub.sec1"),
            snapshot: dir.path().join("absent.bin"),
            key: dir.path().join("mesh/transport.key"),
        };
        std::fs::write(&paths.root_pub, root.root_public_sec1()).unwrap();
        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.managed_relay_suffixes = vec!["relay.proxenos.test".to_string()];
        let (_tap, mut sup) = start_tapped(cfg).await;

        // iroh wraps the relay's refusal, so the grammar is never at the head
        // of the rendered error — these are the real shapes.
        let wrapped = |reason: &str| {
            Some(format!(
                "connection failed (The relay denied our authentication ({reason}))"
            ))
        };

        // `entitlement:` ⇒ gated. The one class that may suggest subscribing.
        sup.core.sample_relay_health(
            vec![(
                managed.clone(),
                false,
                wrapped("entitlement: voucher expired"),
            )],
            1_000,
        );
        let h = &sup.core.relay_health[&managed];
        assert!(h.gated);
        assert_eq!(h.gate_reason, "entitlement: voucher expired");

        // A reason carrying its OWN parens survives intact — the frozen
        // grammar includes `entitlement: invalid voucher (<why>)`, so a
        // stop-at-first-paren scan would truncate a real reason.
        sup.core.sample_relay_health(
            vec![(
                managed.clone(),
                false,
                wrapped("entitlement: invalid voucher (malformed)"),
            )],
            1_000,
        );
        assert_eq!(
            sup.core.relay_health[&managed].gate_reason,
            "entitlement: invalid voucher (malformed)"
        );

        // `unauthorized:` ⇒ NOT gated. A stale snapshot is not a billing
        // problem, and rendering it as one tells the operator to buy a
        // subscription they already have (contract resolution 3).
        sup.core.sample_relay_health(
            vec![(
                managed.clone(),
                false,
                wrapped("unauthorized: endpoint not in mesh membership"),
            )],
            1_000,
        );
        let h = &sup.core.relay_health[&managed];
        assert!(!h.gated, "an authorization deny is never a billing claim");
        assert_eq!(
            h.gate_reason,
            "unauthorized: endpoint not in mesh membership"
        );

        // An unrecognized error is TRANSIENT — never gated. The seat must not
        // invent a subscription claim from an error it cannot read.
        sup.core.sample_relay_health(
            vec![(
                managed.clone(),
                false,
                Some("connection refused (os error 61)".into()),
            )],
            1_000,
        );
        let h = &sup.core.relay_health[&managed];
        assert!(!h.gated);
        assert_eq!(h.gate_reason, "connection refused (os error 61)");

        // A boundary lookalike must not classify as the grammar.
        sup.core.sample_relay_health(
            vec![(managed.clone(), false, Some("notentitlement: nope".into()))],
            1_000,
        );
        assert!(!sup.core.relay_health[&managed].gated);

        // Reconnected: the fold REPLACES, so yesterday's gate reason does not
        // linger on a healthy relay.
        sup.core
            .sample_relay_health(vec![(managed.clone(), true, None)], 1_000);
        let h = &sup.core.relay_health[&managed];
        assert!(!h.gated);
        assert!(h.gate_reason.is_empty());
    }

    /// The phase-10 PRD's hardening H8, the SEAT half: `gate_reason` is
    /// relay-authored, so the bound belongs where the string enters the seat's
    /// RAM state, not only where the app draws it again. Every `classify_deny`
    /// arm must apply it — the transient arm is the one that is easy to lose,
    /// because it is the only arm that never passes through `extract_reason`.
    ///
    /// A regression pin, not a fix: it is green on the tree as it stands, and
    /// before this test `GATE_REASON_MAX` had no coverage at all — deleting the
    /// `truncate` call left the whole workspace green.
    #[test]
    fn a_relay_authored_reason_is_bounded_at_the_seat() {
        // Multi-byte on purpose: a byte-index slice would panic, not truncate.
        let long = "é".repeat(4000);
        let wrapped = |g: &str| {
            format!("connection failed (The relay denied our authentication ({g}{long}))")
        };

        for rendered in [
            wrapped("entitlement: "),
            wrapped("unauthorized: "),
            long.clone(),
        ] {
            let (_, reason) = classify_deny(&rendered);
            assert!(
                reason.len() <= GATE_REASON_MAX,
                "an unbounded relay string reached the seat's RAM state"
            );
            assert!(!reason.is_empty(), "the bound must truncate, not erase");
        }

        // Under the bound the text survives whole — the cap must never eat a
        // real reason from the frozen grammar.
        let (_, reason) = classify_deny(
            "connection failed (The relay denied our authentication (entitlement: voucher expired))",
        );
        assert_eq!(reason, "entitlement: voucher expired");
    }

    /// byzantion/10 audit P21: the tier half of the fold reports the cached
    /// voucher's claim, so it must also report its VALIDITY. An expired cache
    /// otherwise draws a green `subscribed` badge whose tooltip names a date in
    /// the past, right beside the red gate badge and the subscribe banner — the
    /// exact state the pane exists to explain — and it survives restart,
    /// because the cache file is re-read at boot.
    #[tokio::test]
    async fn an_expired_cached_voucher_reports_no_tier() {
        let root = MeshRoot::generate();
        let managed: RelayUrl = "https://fsn1.relay.proxenos.test".parse().unwrap();
        let dir = custody_tempdir();
        let paths = Paths {
            root_pub: dir.path().join("root-pub.sec1"),
            snapshot: dir.path().join("absent.bin"),
            key: dir.path().join("mesh/transport.key"),
        };
        std::fs::write(&paths.root_pub, root.root_public_sec1()).unwrap();
        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        // Without this the relay is not managed and the tier is zeroed for a
        // different reason entirely — a false green on the expiry legs.
        cfg.managed_relay_suffixes = vec!["relay.proxenos.test".to_string()];
        let (_tap, mut sup) = start_tapped(cfg).await;

        let issuer = proxenos_mesh_cert::VoucherIssuerKey::generate();
        let voucher = proxenos_mesh_cert::mint_voucher(
            &issuer,
            proxenos_mesh_cert::RelayVoucherPayload {
                format_version: 0, // stamped by mint
                root_pub_sec1: root.root_public_sec1(),
                tier: proxenos_mesh_cert::VOUCHER_TIER_PREMIUM,
                issued_at_unix: 1_000,
                expires_at_unix: 2_000,
                issuer_key_id: vec![], // stamped by mint
            },
        )
        .unwrap();
        sup.core.relay_auth = Some(proxenos_mesh_cert::encode_token(&voucher));

        // Inside the window: the badge reports what the seat holds.
        sup.core
            .sample_relay_health(vec![(managed.clone(), true, None)], 1_500);
        let h = &sup.core.relay_health[&managed];
        assert_eq!(h.tier, proxenos_mesh_cert::VOUCHER_TIER_PREMIUM);
        assert!(
            h.tier_expiry.starts_with("1970-01-01T00:33:20"),
            "expiry rendered, got {}",
            h.tier_expiry
        );

        // At the bound: mesh-cert's window is exclusive, so this is expired.
        sup.core
            .sample_relay_health(vec![(managed.clone(), true, None)], 2_000);
        let h = &sup.core.relay_health[&managed];
        assert_eq!(h.tier, 0, "expiry is exclusive");
        assert!(h.tier_expiry.is_empty());

        // Well past — where a cancelled subscription settles, and where the
        // stale badge used to sit forever.
        sup.core
            .sample_relay_health(vec![(managed.clone(), true, None)], 9_999);
        let h = &sup.core.relay_health[&managed];
        assert_eq!(h.tier, 0);
        assert!(h.tier_expiry.is_empty());
    }

    /// R4b (`docs/future/0215`): `start` keeps the cached voucher only when it
    /// names the pinned root. Another root's — the cache a root switch leaves
    /// behind — and one that does not decode seed neither the live credential
    /// nor `relay_auth_bound`, the record of what the first bind presented
    /// (the same value feeds the bind; the agora twin pins the wire).
    #[tokio::test]
    async fn start_seeds_a_cached_voucher_only_for_the_pinned_root() {
        let root = MeshRoot::generate();
        let issuer = proxenos_mesh_cert::VoucherIssuerKey::generate();
        let mint_for = |r: &MeshRoot| {
            proxenos_mesh_cert::encode_token(
                &proxenos_mesh_cert::mint_voucher(
                    &issuer,
                    proxenos_mesh_cert::RelayVoucherPayload {
                        format_version: 0, // stamped by mint
                        root_pub_sec1: r.root_public_sec1(),
                        tier: proxenos_mesh_cert::VOUCHER_TIER_PREMIUM,
                        issued_at_unix: 1_000,
                        expires_at_unix: 2_000,
                        issuer_key_id: vec![], // stamped by mint
                    },
                )
                .unwrap(),
            )
        };
        let ours = mint_for(&root);
        use crate::endpoint::CachedVoucher;
        let cases = [
            (
                Some(ours.clone()),
                Some(ours),
                CachedVoucher::Kept,
                "the pinned root's voucher rides",
            ),
            (
                Some(mint_for(&MeshRoot::generate())),
                None,
                CachedVoucher::OtherRoot,
                "another root's voucher (a root switch) never rides",
            ),
            (
                Some("not-a-voucher".to_string()),
                None,
                CachedVoucher::Undecodable,
                "an undecodable cache claims no root",
            ),
            (None, None, CachedVoucher::Absent, "no cache, no credential"),
            (
                Some("  \n".to_string()),
                None,
                CachedVoucher::Absent,
                "a whitespace-only cache is no cache",
            ),
        ];
        for (cached, kept, verdict, what) in cases {
            let dir = custody_tempdir();
            let paths = Paths {
                root_pub: dir.path().join("root-pub.sec1"),
                snapshot: dir.path().join("absent.bin"),
                key: dir.path().join("mesh/transport.key"),
            };
            std::fs::write(&paths.root_pub, root.root_public_sec1()).unwrap();
            let mut cfg = config(&paths, inert_keepalive(), vec![]);
            cfg.relay_auth_token = cached.clone();
            let sup = MeshSupervisor::start(cfg).await.unwrap();
            assert_eq!(sup.core.relay_auth, kept, "{what}");
            assert_eq!(sup.core.relay_auth_bound, kept, "{what} (bound)");
            // The verdict the daemon acts on IS the decision that seeded the
            // bind: one judgment, read back.
            let judgment = sup.voucher_judgment();
            assert_eq!(judgment.verdict, verdict, "{what} (verdict)");
            assert_eq!(
                judgment.root_pub_sec1,
                root.root_public_sec1(),
                "{what} (root)"
            );
            // The token judged is kept only when it was withheld: the daemon
            // removes the cache file by identity with it, never by re-judging.
            let withheld = matches!(
                verdict,
                CachedVoucher::OtherRoot | CachedVoucher::Undecodable
            );
            assert_eq!(
                judgment.judged_token,
                cached.filter(|_| withheld),
                "{what} (judged token)"
            );
        }

        // The screen runs AFTER the root read: an unreadable pinned root still
        // fails startup with the ordinary error, cached voucher or not.
        let dir = custody_tempdir();
        let paths = Paths {
            root_pub: dir.path().join("missing-root-pub.sec1"),
            snapshot: dir.path().join("absent.bin"),
            key: dir.path().join("mesh/transport.key"),
        };
        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.relay_auth_token = Some(mint_for(&root));
        assert!(matches!(
            MeshSupervisor::start(cfg).await,
            Err(MeshStartError::RootPub { .. })
        ));
    }

    /// H7 (byzantion/10.5a): an entitlement deny forces ONE immediate refetch
    /// and is then rate-limited, so a permanently-unpaid mesh cannot hot-loop
    /// the entitlement service while a freshly-paid one activates promptly.
    #[tokio::test]
    async fn entitlement_deny_forces_refresh_once_then_rate_limits() {
        let root = MeshRoot::generate();
        let managed: RelayUrl = "https://fsn1.relay.proxenos.test".parse().unwrap();
        let byo: RelayUrl = "https://byo.example.org".parse().unwrap();
        let dir = custody_tempdir();
        let paths = Paths {
            root_pub: dir.path().join("root-pub.sec1"),
            snapshot: dir.path().join("absent.bin"),
            key: dir.path().join("mesh/transport.key"),
        };
        std::fs::write(&paths.root_pub, root.root_public_sec1()).unwrap();
        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.managed_relay_suffixes = vec!["relay.proxenos.test".to_string()];
        let (forced_tx, mut forced_rx) = mpsc::channel(1);
        cfg.entitlement_refresh = Some(forced_tx);
        let (_tap, mut sup) = start_tapped(cfg).await;

        let deny = |url: &RelayUrl| {
            (
                url.clone(),
                false,
                Some("entitlement: missing voucher".to_string()),
            )
        };

        sup.core.sample_relay_health(vec![deny(&managed)], 1_000);
        assert!(
            forced_rx.try_recv().is_ok(),
            "the first deny forces a fetch"
        );

        // Immediately again: rate-limited.
        sup.core.sample_relay_health(vec![deny(&managed)], 1_001);
        assert!(
            forced_rx.try_recv().is_err(),
            "a second deny inside the window must not queue another fetch"
        );

        // Just inside the window: still limited.
        sup.core.sample_relay_health(
            vec![deny(&managed)],
            1_000 + FORCED_REFRESH_MIN_INTERVAL_SECS - 1,
        );
        assert!(forced_rx.try_recv().is_err());

        // Past it: one more.
        sup.core.sample_relay_health(
            vec![deny(&managed)],
            1_000 + FORCED_REFRESH_MIN_INTERVAL_SECS,
        );
        assert!(forced_rx.try_recv().is_ok(), "the window reopens");

        // A BYO relay's entitlement-shaped deny forces nothing: the seat
        // never had a voucher for it and fetching one changes nothing.
        sup.core.sample_relay_health(vec![deny(&byo)], 9_000);
        assert!(forced_rx.try_recv().is_err());

        // Neither does a non-entitlement deny on the managed relay.
        sup.core.sample_relay_health(
            vec![(
                managed.clone(),
                false,
                Some("unauthorized: endpoint not in mesh membership".into()),
            )],
            9_000,
        );
        assert!(forced_rx.try_recv().is_err());
    }

    /// The dial-time chokepoint, live (two endpoints on loopback): under an
    /// installed LAN-only ceiling, a static peer's out-of-ceiling relay
    /// hint is STRIPPED — once per (peer, epoch) — and the dial still
    /// completes direct on the hints (strip-not-refuse: no DoS lever).
    #[tokio::test]
    async fn out_of_ceiling_static_hint_strips_and_the_dial_completes_direct() {
        let dir = custody_tempdir();
        let id_s = load_or_create_transport_key(&dir.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        let sk_b = random_secret();
        let id_b = *sk_b.public().as_bytes();
        let root = MeshRoot::generate();
        // LAN-only snapshot: the ceiling installs ACTIVE and empty — every
        // relay hint strips.
        let snap = snapshot_bytes(
            &root,
            1,
            &[
                (id_s, "00000000-0000-4000-8000-0000000000d4"),
                (id_b, "00000000-0000-4000-8000-0000000000db"),
            ],
            &[],
        );
        let paths = write_paths(dir.path(), &root, &snap);
        let peer_set = Arc::new(RwLock::new(set_from(&snap, &root.root_public_sec1())));
        let b = Arc::new(
            IrohTransport::bind_local(
                sk_b,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(peer_set),
            )
            .await
            .unwrap()
            .0,
        );

        let static_b = StaticPeer {
            id: id_b,
            relay_url: Some("https://127.0.0.1:9095".into()),
            hints: b.bound_sockets(),
        };
        let (mut tap, sup) = start_tapped(config(&paths, inert_keepalive(), vec![static_b])).await;
        let token = CancellationToken::new();
        let accept_b = {
            let b = b.clone();
            tokio::spawn(async move {
                while let Ok(conn) = b.accept().await {
                    let conn = conn.into_conn_for_test();
                    tokio::spawn(async move {
                        let _ = conn.closed().await;
                    });
                }
            })
        };
        let run = tokio::spawn(sup.run(token.clone()));

        // The epoch-1 strip fired inside start() (pre-tap) and the dial
        // completed DIRECT on the hints regardless — strip-not-refuse.
        await_tap(
            &mut tap,
            "direct dial registered",
            |e| matches!(e, TapEvent::Registered { peer, direction } if *peer == id_b && *direction == "we_dialed"),
        )
        .await;

        // An epoch advance re-arms the once-per-(peer, epoch) dedup: the
        // next composition strips FRESH under epoch 2 — the observable arm.
        let snap2 = snapshot_bytes(
            &root,
            2,
            &[
                (id_s, "00000000-0000-4000-8000-0000000000d4"),
                (id_b, "00000000-0000-4000-8000-0000000000db"),
            ],
            &[],
        );
        std::fs::write(&paths.snapshot, &snap2).unwrap();
        await_tap(&mut tap, "epoch-2 install", |e| {
            matches!(e, TapEvent::SnapshotInstalled { epoch: 2, .. })
        })
        .await;
        let stripped = await_tap(&mut tap, "hint stripped", |e| {
            matches!(e, TapEvent::RelayHintStripped { .. })
        })
        .await;
        assert_eq!(
            stripped,
            TapEvent::RelayHintStripped {
                peer: id_b,
                url: "https://127.0.0.1:9095".into(),
            },
            "the RAW configured hint is named in the strip"
        );

        // Several more poll ticks re-compose (and re-strip) the target —
        // the WARN/tap stays once per (peer, epoch).
        tokio::time::sleep(Duration::from_millis(300)).await;
        while let Ok(ev) = tap.try_recv() {
            assert!(
                !matches!(ev, TapEvent::RelayHintStripped { .. }),
                "relay_hint_stripped must dedup per (peer, epoch): {ev:?}"
            );
        }

        token.cancel();
        run.await.unwrap();
        accept_b.abort();
    }

    /// The second composition site (stoa + inference share `mint_for_peer`):
    /// an out-of-ceiling directory hint strips at mint resolution — once
    /// per (peer, epoch) — and an in-ceiling hint passes through verbatim.
    #[tokio::test]
    async fn mint_for_peer_strips_out_of_ceiling_hints_once_per_epoch() {
        let sk_a = random_secret();
        let (id_a, id_p) = (
            *sk_a.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_a, "00000000-0000-4000-8000-0000000000da"),
            (id_p, "00000000-0000-4000-8000-0000000000d3"),
            // The listing source is a member: a listing only comes from one (t13/92).
            (TEST_COORD, "00000000-0000-4000-8000-0000000000c0"),
        ];
        let snap =
            snapshot_bytes_with_relays(&root, 1, &members, &[("fsn1", "https://127.0.0.1:9092")]);

        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk_a,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let (tx, _rx) = mpsc::channel(64);
        let (tap_tx, mut tap) = mpsc::unbounded_channel();
        let mut core = SupervisorCore {
            transport,
            registrar: Registrar::detached(),
            authorized,
            root_pub: root.root_public_sec1(),
            policy: VerifierPolicy::AllowDevSoftware,
            keepalive: inert_keepalive(),
            static_peers: vec![],
            local_id: id_a,
            directory: BTreeMap::new(),
            coord: None,
            coord_clients: HashMap::new(),
            static_coordinator_ids: HashSet::new(),
            lapse_reported: LapseReported::default(),
            services: vec![],
            poll_interval: Duration::from_millis(50),
            coord_shutdown: None,
            installed: Arc::new(RwLock::new(InstalledSnapshot::default())),
            ceiling: Arc::new(RwLock::new(RelayCeiling::default())),
            relay_selection: None,
            relay_ops: mpsc::unbounded_channel().0,
            relay_transport_bound: false,
            relay_map_belief: vec![],
            relay_auth: None,
            relay_auth_bound: None,
            last_rebind_at: 0,
            managed_suffixes: vec![],
            relay_health: HashMap::new(),
            forced_refresh_at: HashMap::new(),
            entitlement_refresh: None,
            stripped_hint_warned: HashSet::new(),
            rejection_throttle: Mutex::new(RejectionThrottle::default()),
            events: None,
            stoa_handler: None,
            inference_handler: None,
            ssh_handler: None,
            ssh_agent_handler: None,
            agent_slots: HashMap::new(),
            inference_rooms: Default::default(),
            agent_dial_flights: AgentDialFlights::default(),
            capability_key: Some(proxenos_mesh_cert::CapabilityKey::from_seed(&[7u8; 32])),
            capability_key_path: PathBuf::new(),
            registry: HashMap::new(),
            last_presence: HashMap::new(),
            coordinator_sessions: HashSet::new(),
            redial: HashMap::new(),
            last_snapshot_bytes: None,
            reevaluate_refused: Mutex::new(None),
            snapshot_floor: 0,
            keep_installs: None,
            next_conn_id: 1,
            tx,
            tasks: JoinSet::new(),
            tap: Some(tap_tx),
            serving_started: Arc::default(),
        };
        core.on_tick(Some(snap), now_unix());
        let dir_entry = |relay: &str| Event::DirectoryListing {
            source: TEST_COORD,
            entries: vec![crate::coord::NodeAddr {
                endpoint_id: id_p.to_vec(),
                services: vec!["presence".into()],
                relay_url: Some(relay.into()),
                published_at_unix: 0,
            }],
        };

        // Out-of-ceiling directory hint: stripped at mint resolution.
        core.on_event(dir_entry("https://127.0.0.1:9777"));
        while tap.try_recv().is_ok() {}
        let (_, audience, relay_url, hints) = core
            .mint_for_peer(
                "00000000-0000-4000-8000-0000000000d3",
                b"grant".to_vec(),
                "session".into(),
                60,
            )
            .unwrap();
        assert_eq!(audience, id_p);
        assert_eq!(relay_url, None, "out-of-ceiling hint stripped");
        assert!(hints.is_empty());
        assert_eq!(
            tap.try_recv().ok(),
            Some(TapEvent::RelayHintStripped {
                peer: id_p,
                url: "https://127.0.0.1:9777".into(),
            })
        );
        // Same (peer, epoch): still stripped, no second tap/WARN.
        let (_, _, relay_url, _) = core
            .mint_for_peer(
                "00000000-0000-4000-8000-0000000000d3",
                b"grant".to_vec(),
                "session".into(),
                60,
            )
            .unwrap();
        assert_eq!(relay_url, None);
        assert!(tap.try_recv().is_err(), "once per (peer, epoch)");

        // In-ceiling hint: passes through verbatim (the raw string).
        core.on_event(dir_entry("https://127.0.0.1:9092"));
        while tap.try_recv().is_ok() {}
        let (_, _, relay_url, _) = core
            .mint_for_peer(
                "00000000-0000-4000-8000-0000000000d3",
                b"grant".to_vec(),
                "session".into(),
                60,
            )
            .unwrap();
        assert_eq!(relay_url.as_deref(), Some("https://127.0.0.1:9092"));
        assert!(tap.try_recv().is_err(), "an authorized hint never warns");
    }

    /// The byzantion/4.2 status surface, deterministically: presence derives
    /// from PRESENCE conns only, RTT/`path_changes` come from `conn.path()`
    /// (the recorded `PathMetrics` in-process consumer), the directory feeds
    /// `advertises_inference`, a set-unresolvable peer is omitted
    /// (fail-closed), and `Degraded` still counts as present.
    #[tokio::test]
    async fn peer_statuses_report_presence_rtt_and_directory_flags() {
        use proxenos_ipc::PathKind;

        let sk_a = random_secret();
        let id_a = *sk_a.public().as_bytes();
        let id_d = *random_secret().public().as_bytes();
        let id_e = *random_secret().public().as_bytes();
        let id_x = *random_secret().public().as_bytes(); // never a member
        let root = MeshRoot::generate();
        let members = [
            (id_a, "00000000-0000-4000-8000-0000000000da"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
            (id_e, "00000000-0000-4000-8000-0000000000de"),
        ];
        let snap = snapshot_bytes(&root, 1, &members, &[]);

        let authorized = Arc::new(RwLock::new(set_from(&snap, &root.root_public_sec1())));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk_a,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let (tx, _rx) = mpsc::channel(64);
        let mut core = SupervisorCore {
            transport,
            registrar: Registrar::detached(),
            authorized: authorized.clone(),
            root_pub: root.root_public_sec1(),
            policy: VerifierPolicy::AllowDevSoftware,
            keepalive: inert_keepalive(),
            static_peers: vec![],
            local_id: id_a,
            directory: BTreeMap::new(),
            coord: None,
            coord_clients: HashMap::new(),
            static_coordinator_ids: HashSet::new(),
            lapse_reported: LapseReported::default(),
            services: vec![],
            poll_interval: Duration::from_millis(50),
            coord_shutdown: None,
            installed: Arc::new(RwLock::new(InstalledSnapshot::default())),
            ceiling: Arc::new(RwLock::new(RelayCeiling::default())),
            relay_selection: None,
            relay_ops: mpsc::unbounded_channel().0,
            relay_transport_bound: false,
            relay_map_belief: vec![],
            relay_auth: None,
            relay_auth_bound: None,
            last_rebind_at: 0,
            managed_suffixes: vec![],
            relay_health: HashMap::new(),
            forced_refresh_at: HashMap::new(),
            entitlement_refresh: None,
            stripped_hint_warned: HashSet::new(),
            rejection_throttle: Mutex::new(RejectionThrottle::default()),
            events: None,
            stoa_handler: None,
            inference_handler: None,
            ssh_handler: None,
            ssh_agent_handler: None,
            agent_slots: HashMap::new(),
            inference_rooms: Default::default(),
            agent_dial_flights: AgentDialFlights::default(),
            capability_key: None,
            capability_key_path: PathBuf::new(),
            registry: HashMap::new(),
            last_presence: HashMap::new(),
            coordinator_sessions: HashSet::new(),
            redial: HashMap::new(),
            last_snapshot_bytes: Some(snap),
            reevaluate_refused: Mutex::new(None),
            snapshot_floor: 0,
            keep_installs: None,
            next_conn_id: 1,
            tx,
            tasks: JoinSet::new(),
            tap: None,
            serving_started: Arc::default(),
        };

        // dev-d: a real presence registration with live path metrics.
        let d_conn = StubConn::with_metrics(
            id_d,
            PathMetrics {
                path_kind: PathKind::Direct,
                rtt_ms: Some(12.5),
                relay_url: None,
                path_changes: 2,
            },
        );
        core.register_stub(Arc::new(d_conn), Direction::TheyDialed);
        // dev-e: a stoa-only connection — transport, never a liveness signal.
        let e_entry = SupervisedConn {
            id: 100,
            conn: Held::Usable(Arc::new(StubConn::new(id_e))),
            direction: Direction::TheyDialed,
            kind: ConnKind::Stoa,
            machine: ConnMachine::new(core.thresholds()),
            admitted_services: Vec::new(),
            served_keys: Vec::new(),
            seat_closing: CancellationToken::new(),
            last_rtt: None,
        };
        core.registry.entry(id_e).or_default().push(e_entry);
        // id_x: a presence conn for a NON-member (inserted directly — the
        // mid-sweep race shape): no set-resolvable device UUID ⇒ omitted.
        let x_entry = SupervisedConn {
            id: 101,
            conn: Held::Usable(Arc::new(StubConn::new(id_x))),
            direction: Direction::TheyDialed,
            kind: ConnKind::Presence,
            machine: ConnMachine::new(core.thresholds()),
            admitted_services: Vec::new(),
            served_keys: Vec::new(),
            seat_closing: CancellationToken::new(),
            last_rtt: None,
        };
        core.registry.entry(id_x).or_default().push(x_entry);
        // The directory advertises inference for dev-d only.
        core.on_event(Event::DirectoryListing {
            source: TEST_COORD,
            entries: vec![
                crate::coord::NodeAddr {
                    endpoint_id: id_d.to_vec(),
                    services: vec!["presence".into(), "inference".into()],
                    relay_url: None,
                    published_at_unix: 0,
                },
                crate::coord::NodeAddr {
                    endpoint_id: id_e.to_vec(),
                    services: vec!["presence".into()],
                    relay_url: None,
                    published_at_unix: 0,
                },
            ],
        });

        let mut statuses = core.peer_statuses();
        statuses.sort_by(|a, b| a.device_uuid.cmp(&b.device_uuid));
        assert_eq!(statuses.len(), 2, "the non-member row is omitted");
        let d = &statuses[0];
        assert_eq!(d.device_uuid, "00000000-0000-4000-8000-0000000000dd");
        assert_eq!(d.endpoint_id, id_d);
        assert!(d.present);
        assert_eq!(d.rtt_ms, Some(12.5));
        assert_eq!(d.path_changes, 2);
        assert!(d.advertises_inference);
        let e = &statuses[1];
        assert_eq!(e.device_uuid, "00000000-0000-4000-8000-0000000000de");
        assert!(!e.present, "stoa conns never feed presence");
        assert!(!e.advertises_inference);

        // Degraded (missed pings under the gone threshold) still presents.
        let key = ConnKey { peer: id_d, id: 1 };
        core.on_event(Event::MissedPing { key });
        core.on_event(Event::MissedPing { key });
        let statuses = core.peer_statuses();
        let d = statuses
            .iter()
            .find(|s| s.device_uuid == "00000000-0000-4000-8000-0000000000dd")
            .expect("dev-d still supervised");
        assert!(d.present, "Degraded is present — teardown happens at Gone");
    }

    /// byzantion/1.4 endpoint-pair half: `path_report`s arrive at the
    /// keepalive cadence with all five fields, `path_kind=direct` on loopback
    /// (`bind_local`, RelayMode::Disabled), no relay_url, and a real smoothed
    /// RTT — on BOTH sides, with each side's registered direction.
    #[tokio::test]
    async fn path_report_at_keepalive_cadence_with_direct_loopback_fields() {
        let dir_a = custody_tempdir();
        let dir_b = custody_tempdir();
        let key_a = dir_a.path().join("mesh/transport.key");
        let key_b = dir_b.path().join("mesh/transport.key");
        let id_a = load_or_create_transport_key(&key_a).unwrap().endpoint_id();
        let id_b = load_or_create_transport_key(&key_b).unwrap().endpoint_id();
        let root = MeshRoot::generate();
        let members = [
            (id_a, "00000000-0000-4000-8000-0000000000da"),
            (id_b, "00000000-0000-4000-8000-0000000000db"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let paths_a = write_paths(dir_a.path(), &root, &snap1);
        let paths_b = write_paths(dir_b.path(), &root, &snap1);
        let knobs = KeepaliveConfig {
            interval: Duration::from_millis(50),
            degraded_misses: 2,
            gone_misses: 4,
        };

        let (mut tap_b, sup_b) = start_tapped(config(&paths_b, knobs, vec![])).await;
        let b_hints = sup_b.bound_sockets();
        let token_b = CancellationToken::new();
        let run_b = tokio::spawn(sup_b.run(token_b.clone()));
        let (mut tap_a, sup_a) = start_tapped(config(
            &paths_a,
            knobs,
            vec![StaticPeer {
                id: id_b,
                relay_url: None,
                hints: b_hints,
            }],
        ))
        .await;
        let token_a = CancellationToken::new();
        let run_a = tokio::spawn(sup_a.run(token_a.clone()));

        // Four reports per side = four keepalive ticks each — the cadence
        // property is that they KEEP arriving, one per tick, while the pair
        // just sits there Up (no transition ever fires between them).
        for (tap, peer, direction, name) in [
            (&mut tap_a, id_b, "we_dialed", "a"),
            (&mut tap_b, id_a, "they_dialed", "b"),
        ] {
            for i in 0..4 {
                let ev = await_tap(
                    tap,
                    "path_report",
                    |e| matches!(e, TapEvent::PathReport { peer: p, .. } if *p == peer),
                )
                .await;
                let TapEvent::PathReport {
                    direction: d,
                    path_kind,
                    rtt_ms,
                    relay_url,
                    ..
                } = ev
                else {
                    unreachable!()
                };
                assert_eq!(d, direction, "{name} report #{i} direction");
                assert_eq!(
                    path_kind, "direct",
                    "{name} report #{i}: loopback is direct"
                );
                assert_eq!(relay_url, "-", "{name} report #{i}: no relay on loopback");
                assert!(
                    rtt_ms.parse::<f64>().is_ok_and(|v| v >= 0.0),
                    "{name} report #{i}: selected-path RTT populated, got {rtt_ms:?}"
                );
            }
        }

        token_a.cancel();
        run_a.await.unwrap();
        token_b.cancel();
        run_b.await.unwrap();
    }

    /// byzantion/1.4 step-method half (the sweep-race idiom): emission is
    /// UNCONDITIONAL — with NO pong ever flowing, and even once the machine
    /// has degraded, every `PathReportTick` still emits, with the values
    /// verbatim from `path()`; a tick for a torn-down key emits nothing.
    #[tokio::test]
    async fn path_report_unconditional_without_pongs_and_verbatim_from_path() {
        let sk_a = random_secret();
        let (id_a, id_p) = (
            *sk_a.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_a, "00000000-0000-4000-8000-0000000000da"),
            (id_p, "00000000-0000-4000-8000-0000000000d3"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(set_from(&snap1, &root.root_public_sec1())));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk_a,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let (tx, _rx) = mpsc::channel(64);
        let (tap_tx, mut tap) = mpsc::unbounded_channel();
        let mut core = SupervisorCore {
            transport,
            registrar: Registrar::detached(),
            authorized,
            root_pub: root.root_public_sec1(),
            policy: VerifierPolicy::AllowDevSoftware,
            keepalive: inert_keepalive(),
            static_peers: vec![],
            local_id: id_a,
            directory: BTreeMap::new(),
            coord: None,
            coord_clients: HashMap::new(),
            static_coordinator_ids: HashSet::new(),
            lapse_reported: LapseReported::default(),
            services: vec![],
            poll_interval: Duration::from_millis(50),
            coord_shutdown: None,
            installed: Arc::new(RwLock::new(InstalledSnapshot::default())),
            ceiling: Arc::new(RwLock::new(RelayCeiling::default())),
            relay_selection: None,
            relay_ops: mpsc::unbounded_channel().0,
            relay_transport_bound: false,
            relay_map_belief: vec![],
            relay_auth: None,
            relay_auth_bound: None,
            last_rebind_at: 0,
            managed_suffixes: vec![],
            relay_health: HashMap::new(),
            forced_refresh_at: HashMap::new(),
            entitlement_refresh: None,
            stripped_hint_warned: HashSet::new(),
            rejection_throttle: Mutex::new(RejectionThrottle::default()),
            events: None,
            stoa_handler: None,
            inference_handler: None,
            ssh_handler: None,
            ssh_agent_handler: None,
            agent_slots: HashMap::new(),
            inference_rooms: Default::default(),
            agent_dial_flights: AgentDialFlights::default(),
            capability_key: None,
            capability_key_path: PathBuf::new(),
            registry: HashMap::new(),
            last_presence: HashMap::new(),
            coordinator_sessions: HashSet::new(),
            redial: HashMap::new(),
            last_snapshot_bytes: Some(snap1),
            reevaluate_refused: Mutex::new(None),
            snapshot_floor: 0,
            keep_installs: None,
            next_conn_id: 1,
            tx,
            tasks: JoinSet::new(),
            tap: Some(tap_tx),
            serving_started: Arc::default(),
        };

        let stub = StubConn::with_metrics(
            id_p,
            PathMetrics {
                path_kind: proxenos_ipc::PathKind::Relay,
                rtt_ms: Some(12.34),
                relay_url: Some("https://fsn1.relay.example".to_string()),
                path_changes: 0,
            },
        );
        core.register_stub(Arc::new(stub), Direction::WeDialed);
        let key = ConnKey { peer: id_p, id: 1 };
        while tap.try_recv().is_ok() {} // drain register's own tap events

        let expected = TapEvent::PathReport {
            peer: id_p,
            direction: "we_dialed",
            path_kind: "relay",
            rtt_ms: "12.3".to_string(),
            relay_url: "https://fsn1.relay.example".to_string(),
        };
        // Healthy, degraded after misses, still degrading — the tick emits
        // identically at every point; no pong is ever fed.
        for phase in ["fresh", "after_miss_1", "after_miss_2_degraded"] {
            core.on_event(Event::PathReportTick { key });
            assert_eq!(
                tap.try_recv().ok().as_ref(),
                Some(&expected),
                "path_report emitted unconditionally ({phase})"
            );
            core.on_event(Event::MissedPing { key });
            while tap.try_recv().is_ok() {} // presence transitions are not under test
        }

        // A late tick for a key that no longer exists (torn down / never
        // registered) is dropped silently.
        core.on_event(Event::PathReportTick {
            key: ConnKey {
                peer: id_p,
                id: 999,
            },
        });
        assert!(tap.try_recv().is_err(), "no report for an unknown key");
    }

    // ---- byzantion/2.1: the coordinator source, reconciliation, derived
    // dialing, and the one-gate source arbitration ----

    use crate::coord::{self, CoordRequest, CoordResponse, coord_request, coord_response};
    use std::sync::Mutex as StdMutex;

    /// A minimal in-test coordinator serving `proxenos/coord/1` from mutable
    /// stub state. The code under test is the DAEMON-SIDE client; the real
    /// server has its own matrix in proxenos-agora (right dependency
    /// direction — agora depends on this crate, never the reverse).
    #[derive(Default)]
    struct StubState {
        snapshot: Vec<u8>,
        epoch: u64,
        listing: Vec<coord::NodeAddr>,
        received_publishes: Vec<Vec<u8>>,
        received_dir_entries: Vec<coord::NodeAddr>,
    }

    fn stub_response(
        state: &Arc<StdMutex<StubState>>,
        authority: &[u8],
        req: CoordRequest,
    ) -> Option<CoordResponse> {
        let body = match req.body? {
            coord_request::Body::Fetch(f) => {
                if f.authority_key_sec1 != authority {
                    coord_response::Body::FetchRefused(coord::FetchRefused {
                        reason: "unknown authority".into(),
                    })
                } else {
                    let st = state.lock().unwrap();
                    match f.installed_epoch.cmp(&st.epoch) {
                        std::cmp::Ordering::Less => {
                            coord_response::Body::Newer(coord::FetchNewer {
                                snapshot: st.snapshot.clone(),
                            })
                        }
                        std::cmp::Ordering::Equal => {
                            coord_response::Body::NotNewer(coord::FetchNotNewer {})
                        }
                        std::cmp::Ordering::Greater => {
                            coord_response::Body::SendMeYours(coord::FetchSendMeYours {})
                        }
                    }
                }
            }
            coord_request::Body::Publish(pb) => {
                state.lock().unwrap().received_publishes.push(pb.snapshot);
                coord_response::Body::Installed(coord::PublishInstalled { epoch: 0 })
            }
            coord_request::Body::DirPublish(d) => {
                if let Some(entry) = d.entry {
                    state.lock().unwrap().received_dir_entries.push(entry);
                }
                coord_response::Body::DirAck(coord::DirectoryAck {})
            }
            coord_request::Body::DirQuery(_) => {
                coord_response::Body::Listing(coord::DirectoryListing {
                    entries: state.lock().unwrap().listing.clone(),
                })
            }
        };
        Some(CoordResponse { body: Some(body) })
    }

    /// Serve stub coordination on `transport`; a watch send pushes Notify to
    /// every live connection (the push path under test).
    fn spawn_stub_coord(
        transport: Arc<IrohTransport>,
        authority: Vec<u8>,
        state: Arc<StdMutex<StubState>>,
        notify_rx: tokio::sync::watch::Receiver<u64>,
    ) {
        tokio::spawn(async move {
            loop {
                let Ok(conn) = transport.accept().await else {
                    return;
                };
                let conn = conn.into_conn_for_test();
                let state = state.clone();
                let authority = authority.clone();
                let mut rx = notify_rx.clone();
                tokio::spawn(async move {
                    loop {
                        tokio::select! {
                            res = conn.accept_stream() => {
                                let Ok(mut stream) = res else { return };
                                let Ok(req) = coord::read_frame::<_, CoordRequest>(&mut stream).await else {
                                    return;
                                };
                                let Some(resp) = stub_response(&state, &authority, req) else {
                                    return;
                                };
                                if coord::write_frame(&mut stream, &resp).await.is_err() {
                                    return;
                                }
                            }
                            res = rx.changed() => {
                                if res.is_err() { return; }
                                let epoch = *rx.borrow_and_update();
                                let Ok(mut stream) = conn.open_stream().await else { return };
                                let _ = coord::write_frame(&mut stream, &coord::Notify {
                                    authority_key_sec1: authority.clone(),
                                    epoch,
                                }).await;
                            }
                        }
                    }
                });
            }
        });
    }

    #[tokio::test]
    async fn coordinator_source_installs_via_push_and_tears_down_files_untouched() {
        let dir = custody_tempdir();
        let key_path = dir.path().join("mesh/transport.key");
        let id_s = load_or_create_transport_key(&key_path)
            .unwrap()
            .endpoint_id();
        let (sk_d, sk_c) = (random_secret(), random_secret());
        let (id_d, id_c) = (*sk_d.public().as_bytes(), *sk_c.public().as_bytes());
        let root = MeshRoot::generate();
        let members = [
            (id_s, "00000000-0000-4000-8000-0000000000d4"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
            (id_c, "00000000-0000-4000-8000-0000000000c0"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let snap2 = snapshot_bytes(
            &root,
            2,
            &members,
            &["00000000-0000-4000-8000-0000000000dd"],
        );
        let paths = write_paths(dir.path(), &root, &snap1);

        // The stub coordinator + the raw presence peer d.
        let coord_set = Arc::new(RwLock::new(set_from(&snap1, &root.root_public_sec1())));
        let coord_transport = Arc::new(
            IrohTransport::bind_local(
                sk_c,
                vec![crate::COORD_ALPN.to_vec()],
                AdmissionHook::new(coord_set.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let state = Arc::new(StdMutex::new(StubState {
            snapshot: snap1.clone(),
            epoch: 1,
            ..Default::default()
        }));
        let (notify_tx, notify_rx) = tokio::sync::watch::channel(0u64);
        spawn_stub_coord(
            coord_transport.clone(),
            root.root_public_sec1(),
            state.clone(),
            notify_rx,
        );
        let d = Arc::new(
            IrohTransport::bind_local(
                sk_d,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(coord_set),
            )
            .await
            .unwrap()
            .0,
        );
        let mut d_causes = spawn_close_reporter(d.clone());

        // Poll deliberately way past PATIENCE: only the PUSH path can
        // deliver the update in time — this test pins push, the poll
        // backstop is the arbitration tests' territory.
        let mut cfg = config(
            &paths,
            inert_keepalive(),
            vec![StaticPeer {
                id: id_d,
                relay_url: None,
                hints: d.bound_sockets(),
            }],
        );
        cfg.poll_interval = Duration::from_secs(300);
        cfg.coordinators = vec![CoordinatorPeer {
            id: id_c,
            relay_url: None,
            hints: coord_transport.bound_sockets(),
        }];
        let (mut tap, sup) = start_tapped(cfg).await;
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));
        await_tap(
            &mut tap,
            "we_dialed d",
            |e| matches!(e, TapEvent::Registered { peer, .. } if *peer == id_d),
        )
        .await;

        // The coordinator advances to epoch 2 (d revoked) and pushes.
        {
            let mut st = state.lock().unwrap();
            st.snapshot = snap2.clone();
            st.epoch = 2;
        }
        notify_tx.send(2).unwrap();

        // Push → fetch → the ONE gate (source attributed) → immediate sweep.
        let ev = await_tap(&mut tap, "snapshot_installed(coordinator)", |e| {
            matches!(e, TapEvent::SnapshotInstalled { .. })
        })
        .await;
        assert!(
            matches!(
                ev,
                TapEvent::SnapshotInstalled {
                    epoch: 2,
                    source: "coordinator"
                }
            ),
            "the install attributes to the coordinator source: {ev:?}"
        );
        let ev = await_tap(
            &mut tap,
            "conn_closed(revoked) for d",
            |e| matches!(e, TapEvent::Closed { peer, .. } if *peer == id_d),
        )
        .await;
        assert!(matches!(ev, TapEvent::Closed { reason, .. } if reason == "revoked"));
        let cause = tokio::time::timeout(PATIENCE, d_causes.recv())
            .await
            .expect("d observed the close")
            .unwrap();
        assert_eq!(
            cause,
            CloseCause::Peer {
                code: 2,
                reason: b"revoked".to_vec(),
            }
        );

        // Zero consumer file touches: the snapshot file still holds epoch 1.
        assert_eq!(
            std::fs::read(&paths.snapshot).unwrap(),
            snap1,
            "the coordinator channel must never rewrite the consumer's file"
        );

        token.cancel();
        run.await.unwrap();
    }

    #[tokio::test]
    async fn client_refeeds_a_stale_coordinator_and_republishes_on_reconnect() {
        let dir = custody_tempdir();
        let key_path = dir.path().join("mesh/transport.key");
        let id_s = load_or_create_transport_key(&key_path)
            .unwrap()
            .endpoint_id();
        let sk_c = random_secret();
        let id_c = *sk_c.public().as_bytes();
        let root = MeshRoot::generate();
        let members = [
            (id_s, "00000000-0000-4000-8000-0000000000d4"),
            (id_c, "00000000-0000-4000-8000-0000000000c0"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let snap2 = snapshot_bytes(&root, 2, &members, &[]);
        // The supervisor boots on epoch 2; the coordinator is STALE at 1.
        let paths = write_paths(dir.path(), &root, &snap2);

        let coord_set = Arc::new(RwLock::new(set_from(&snap2, &root.root_public_sec1())));
        let coord_transport = Arc::new(
            IrohTransport::bind_local(
                sk_c,
                vec![crate::COORD_ALPN.to_vec()],
                AdmissionHook::new(coord_set),
            )
            .await
            .unwrap()
            .0,
        );
        let state = Arc::new(StdMutex::new(StubState {
            snapshot: snap1,
            epoch: 1,
            listing: vec![coord::NodeAddr {
                endpoint_id: vec![0xee; 32],
                services: vec![crate::PRESENCE_SERVICE.into()],
                relay_url: None,
                published_at_unix: 1,
            }],
            ..Default::default()
        }));
        let (_notify_tx, notify_rx) = tokio::sync::watch::channel(0u64);
        spawn_stub_coord(
            coord_transport.clone(),
            root.root_public_sec1(),
            state.clone(),
            notify_rx,
        );

        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.poll_interval = Duration::from_millis(100);
        cfg.coordinators = vec![CoordinatorPeer {
            id: id_c,
            relay_url: None,
            hints: coord_transport.bound_sockets(),
        }];
        let (mut tap, sup) = start_tapped(cfg).await;
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));

        // The first poll: claim 2 > stub 1 → send-me-yours → the client
        // re-feeds the coordinator (every member is a re-feeder) — and its
        // self-published NodeAddr landed on connect, presence only.
        tokio::time::timeout(PATIENCE, async {
            loop {
                {
                    let st = state.lock().unwrap();
                    if st.received_publishes.contains(&snap2) && !st.received_dir_entries.is_empty()
                    {
                        break;
                    }
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("reconciliation publish + self-publish");
        {
            let st = state.lock().unwrap();
            let entry = &st.received_dir_entries[0];
            assert_eq!(entry.endpoint_id, id_s.to_vec(), "about-self");
            assert_eq!(
                entry.services,
                vec![crate::PRESENCE_SERVICE.to_string()],
                "presence ONLY — no other service string is published this phase"
            );
            assert!(entry.published_at_unix > 0, "publisher-stamped");
        }

        // The directory listing flowed into the derived-dialing input.
        await_tap(
            &mut tap,
            "directory listing",
            |e| matches!(e, TapEvent::Directory { ids } if ids.contains(&[0xee; 32])),
        )
        .await;

        token.cancel();
        run.await.unwrap();
    }

    #[tokio::test]
    async fn derived_dial_targets_respect_presence_self_override_and_membership() {
        // Deterministic, driven through the core's step methods.
        let dir = custody_tempdir();
        let key_path = dir.path().join("mesh/transport.key");
        let id_self = load_or_create_transport_key(&key_path)
            .unwrap()
            .endpoint_id();
        let (id_m, id_n, id_s, id_x) = ([1u8; 32], [2u8; 32], [3u8; 32], [4u8; 32]);
        let root = MeshRoot::generate();
        // Membership: self, M (presence), N (no presence), S (static too).
        // X advertises presence but is NOT a member. The relay ceiling
        // authorizes every hint used below, so composition semantics stay
        // observable through the byzantion/5.3 chokepoint (in-ceiling
        // hints pass verbatim).
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_m, "00000000-0000-4000-8000-0000000000d2"),
            (id_n, "00000000-0000-4000-8000-6e0000000000"),
            (id_s, "00000000-0000-4000-8000-0000000000d4"),
            // The listing source is a member: a listing only comes from one (t13/92).
            (TEST_COORD, "00000000-0000-4000-8000-0000000000c0"),
        ];
        let snap1 = snapshot_bytes_with_relays(
            &root,
            1,
            &members,
            &[
                ("st", "https://static.example"),
                ("dir", "https://dir.example"),
                ("dir-s", "https://dir-s.example"),
            ],
        );
        let paths = write_paths(dir.path(), &root, &snap1);
        let static_hint: SocketAddr = "127.0.0.1:52400".parse().unwrap();
        let cfg = config(
            &paths,
            inert_keepalive(),
            vec![StaticPeer {
                id: id_s,
                relay_url: Some("https://static.example".into()),
                hints: vec![static_hint],
            }],
        );
        let (_tap, mut sup) = start_tapped(cfg).await;

        let entry = |id: [u8; 32], services: Vec<&str>, relay: Option<&str>| coord::NodeAddr {
            endpoint_id: id.to_vec(),
            services: services.into_iter().map(String::from).collect(),
            relay_url: relay.map(String::from),
            published_at_unix: 1,
        };
        sup.core.on_event(Event::DirectoryListing {
            source: TEST_COORD,
            entries: vec![
                entry(id_self, vec!["presence"], None),
                entry(id_m, vec!["presence"], Some("https://dir.example")),
                entry(id_n, vec!["future-service"], None),
                entry(id_s, vec!["presence"], Some("https://dir-s.example")),
                entry(id_x, vec!["presence"], None),
            ],
        });

        let targets = sup.core.dial_targets();
        let find = |id: MeshId| targets.iter().find(|t| t.id == id);
        // The static entry wins for S: operator hints + relay, exactly once.
        let s = find(id_s).expect("static target present");
        assert_eq!(s.relay_url.as_deref(), Some("https://static.example"));
        assert_eq!(s.hints, vec![static_hint]);
        assert_eq!(targets.iter().filter(|t| t.id == id_s).count(), 1);
        // M derives with the directory relay; never self; no presence = no
        // target.
        let m = find(id_m).expect("derived member target");
        assert_eq!(m.relay_url.as_deref(), Some("https://dir.example"));
        assert!(m.hints.is_empty(), "the directory carries NO addresses");
        assert!(find(id_self).is_none(), "never self-dial");
        assert!(find(id_n).is_none(), "no presence advertised = no dial");
        // X advertises presence but is NOT a member. Since M8/R28 membership
        // gates a DERIVED candidate at the TARGET layer (so a hostile
        // directory cannot grow the `relay_hint_stripped` dedup set), and
        // `reconcile_redials` still re-reads membership pre-dial — the two
        // checks are the target bound and the revoked-while-backing-off
        // re-check, not a duplicate.
        assert!(
            find(id_x).is_none(),
            "a non-member never reaches the target layer"
        );
        sup.core.reconcile_redials();
        assert!(
            !sup.core.redial.contains_key(&id_x),
            "a non-member is never dialed, presence or not"
        );
        assert!(sup.core.redial.contains_key(&id_m));
    }

    /// M8/R29 — one coordinator's listing replaces only ITS OWN slice.
    ///
    /// `Event::DirectoryListing` carried no source and the arm was a full
    /// `self.directory = …`. Every coordinator client — static
    /// `[[mesh.coordinators]]` entries AND every byzantion/5.4 derived target
    /// — sends that event from its own `poll_once` on its own poll interval,
    /// so with N > 1 the map was whatever the last responder said: coordinator
    /// B's answer blanked coordinator A's rows until A polled again, and an
    /// empty or lagging answer blanked the fleet's derived dialing outright.
    /// Consequence is churn/availability, never authority (membership gates at
    /// dial AND at admission) — which is why the fix is a bounded map, not a
    /// trust decision.
    #[tokio::test]
    async fn a_second_coordinators_listing_replaces_only_its_own_directory_slice() {
        let dir = custody_tempdir();
        let key_path = dir.path().join("mesh/transport.key");
        let id_self = load_or_create_transport_key(&key_path)
            .unwrap()
            .endpoint_id();
        let (id_m, id_n) = ([1u8; 32], [2u8; 32]);
        let (coord_a, coord_b) = ([0xa1u8; 32], [0xb2u8; 32]);
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_m, "00000000-0000-4000-8000-0000000000d2"),
            (id_n, "00000000-0000-4000-8000-0000000000d3"),
            // The listing source is a member: a listing only comes from one (t13/92).
            (coord_a, "00000000-0000-4000-8000-00000000c0a1"),
            (coord_b, "00000000-0000-4000-8000-00000000c0b2"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let paths = write_paths(dir.path(), &root, &snap1);
        let cfg = config(&paths, inert_keepalive(), vec![]);
        let (_tap, mut sup) = start_tapped(cfg).await;

        let entry = |id: [u8; 32]| coord::NodeAddr {
            endpoint_id: id.to_vec(),
            services: vec!["presence".to_string()],
            relay_url: None,
            published_at_unix: 1,
        };
        let target_ids = |core: &SupervisorCore| {
            let mut ids: Vec<MeshId> = core.directory_union().keys().copied().collect();
            ids.sort();
            ids
        };

        // A knows about M.
        sup.core.on_event(Event::DirectoryListing {
            source: coord_a,
            entries: vec![entry(id_m)],
        });
        assert_eq!(target_ids(&sup.core), vec![id_m]);

        // B answers next and knows only about N. Pre-fix this REPLACED the
        // whole map and M vanished from derived dialing until A polled again.
        sup.core.on_event(Event::DirectoryListing {
            source: coord_b,
            entries: vec![entry(id_n)],
        });
        assert_eq!(
            target_ids(&sup.core),
            vec![id_m, id_n],
            "each coordinator contributes its own slice; neither blanks the other"
        );
        let mut dialed: Vec<MeshId> = sup.core.dial_targets().iter().map(|t| t.id).collect();
        dialed.sort();
        assert_eq!(dialed, vec![id_m, id_n], "both members stay dialable");

        // B goes empty — "I know of nobody". That clears B's slice and
        // NOTHING else.
        sup.core.on_event(Event::DirectoryListing {
            source: coord_b,
            entries: vec![],
        });
        assert_eq!(
            target_ids(&sup.core),
            vec![id_m],
            "an empty listing clears only its own source"
        );

        // And a listing is length-capped: it is remote-supplied and had no
        // bound of any kind.
        let flood: Vec<coord::NodeAddr> = (0..(MAX_DIRECTORY_ENTRIES_PER_LISTING + 500))
            .map(|i| {
                let mut id = [0u8; 32];
                id[0..8].copy_from_slice(&(i as u64).to_le_bytes());
                id[31] = 0x7f; // never collides with id_m / id_n / self
                entry(id)
            })
            .collect();
        sup.core.on_event(Event::DirectoryListing {
            source: coord_b,
            entries: flood,
        });
        assert_eq!(
            sup.core.directory.get(&coord_b).map(HashMap::len),
            Some(MAX_DIRECTORY_ENTRIES_PER_LISTING),
            "a listing contributes at most the cap"
        );
    }

    /// M8/R28 — a coordinator-supplied directory cannot grow the
    /// `relay_hint_stripped` dedup set without bound.
    ///
    /// `self.directory` is replaced wholesale from a remote listing with no
    /// membership filter and no size cap. Pre-fix, `dial_targets` handed EVERY
    /// row to `filter_relay_hint` before any authorization check (the check
    /// lived downstream in `reconcile_redials`), so an out-of-ceiling
    /// `relay_url` on a fabricated 32-byte endpoint id inserted a
    /// `(peer, epoch)` entry — and emitted a WARN — per row. The set's only
    /// prune fires inside `try_install`'s `Installed` arm, so in steady state
    /// it never runs and a coordinator rotating ids grew it every tick,
    /// forever.
    #[tokio::test]
    async fn a_hostile_directory_cannot_grow_the_stripped_hint_dedup_set() {
        let dir = custody_tempdir();
        let key_path = dir.path().join("mesh/transport.key");
        let id_self = load_or_create_transport_key(&key_path)
            .unwrap()
            .endpoint_id();
        let id_m = [1u8; 32];
        let root = MeshRoot::generate();
        // Membership is self + M. The ceiling authorizes ONLY dir.example, so
        // every fabricated peer's hint is out-of-ceiling and would strip.
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_m, "00000000-0000-4000-8000-0000000000d2"),
            // The listing source is a member: a listing only comes from one (t13/92).
            (TEST_COORD, "00000000-0000-4000-8000-0000000000c0"),
        ];
        let snap1 =
            snapshot_bytes_with_relays(&root, 1, &members, &[("dir", "https://dir.example")]);
        let paths = write_paths(dir.path(), &root, &snap1);
        let cfg = config(&paths, inert_keepalive(), vec![]);
        let (_tap, mut sup) = start_tapped(cfg).await;

        let entry = |id: [u8; 32], relay: Option<&str>| coord::NodeAddr {
            endpoint_id: id.to_vec(),
            services: vec!["presence".to_string()],
            relay_url: relay.map(String::from),
            published_at_unix: 1,
        };

        // Ten "poll ticks", each carrying a fresh batch of fabricated
        // non-member peers with an out-of-ceiling relay hint — the exact
        // shape a hostile or compromised coordinator can drive forever.
        for round in 0..10u8 {
            let mut entries = vec![entry(id_m, Some("https://dir.example"))];
            for i in 0..50u8 {
                let mut fake = [0u8; 32];
                fake[0] = 0x80 | round;
                fake[1] = i;
                entries.push(entry(fake, Some("https://evil.example")));
            }
            sup.core.on_event(Event::DirectoryListing {
                source: TEST_COORD,
                entries,
            });
            let targets = sup.core.dial_targets();
            assert!(
                sup.core.stripped_hint_warned.is_empty(),
                "round {round}: {} dedup entries — membership must gate a \
                 derived candidate BEFORE the ceiling chokepoint",
                sup.core.stripped_hint_warned.len()
            );
            assert_eq!(
                targets.len(),
                1,
                "round {round}: only the MEMBER derives a dial target"
            );
            assert_eq!(targets[0].id, id_m);
            assert_eq!(
                targets[0].relay_url.as_deref(),
                Some("https://dir.example"),
                "round {round}: the member's in-ceiling hint still passes verbatim"
            );
        }

        assert!(
            sup.core.stripped_hint_warned.is_empty(),
            "500 fabricated non-member rows across 10 rounds left {} dedup \
             entries; membership must gate BEFORE the ceiling chokepoint",
            sup.core.stripped_hint_warned.len()
        );
    }

    /// The bound on R28's fix: a MEMBER whose hint is out-of-ceiling is still
    /// stripped, still warned once per (peer, epoch), and still dialed on its
    /// remaining paths — strip-not-refuse is unchanged.
    #[tokio::test]
    async fn a_members_out_of_ceiling_hint_still_strips_exactly_once() {
        let dir = custody_tempdir();
        let key_path = dir.path().join("mesh/transport.key");
        let id_self = load_or_create_transport_key(&key_path)
            .unwrap()
            .endpoint_id();
        let id_m = [1u8; 32];
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_m, "00000000-0000-4000-8000-0000000000d2"),
            // The listing source is a member: a listing only comes from one (t13/92).
            (TEST_COORD, "00000000-0000-4000-8000-0000000000c0"),
        ];
        let snap1 =
            snapshot_bytes_with_relays(&root, 1, &members, &[("dir", "https://dir.example")]);
        let paths = write_paths(dir.path(), &root, &snap1);
        let cfg = config(&paths, inert_keepalive(), vec![]);
        let (_tap, mut sup) = start_tapped(cfg).await;

        sup.core.on_event(Event::DirectoryListing {
            source: TEST_COORD,
            entries: vec![coord::NodeAddr {
                endpoint_id: id_m.to_vec(),
                services: vec!["presence".to_string()],
                relay_url: Some("https://evil.example".into()),
                published_at_unix: 1,
            }],
        });
        for _ in 0..5 {
            let targets = sup.core.dial_targets();
            assert_eq!(targets.len(), 1, "the member is still a dial target");
            assert_eq!(
                targets[0].relay_url, None,
                "an out-of-ceiling hint STRIPS; the dial proceeds without it"
            );
        }
        assert_eq!(
            sup.core.stripped_hint_warned.len(),
            1,
            "once per (peer, epoch), not once per pass"
        );
    }

    const KEPT: &str = "mesh/snapshot.kept.bin";

    /// Whether a seat on list `file` takes the machine R back. `kept` = the
    /// seat also kept epoch 2, which removes R. No coordinator is configured,
    /// so nothing can tell it about epoch 2 again. The daemon's half, a real
    /// restart through its writer, is `kept_list_tests` there.
    ///
    /// Answers the epoch and R's membership after the start, and whether a
    /// connection to R was registered.
    async fn start_and_watch(file: u64, kept: bool) -> (u64, bool, bool) {
        const DEV_S: &str = "00000000-0000-4000-8000-0000000000e5";
        const DEV_R: &str = "00000000-0000-4000-8000-0000000000e6";
        let dir = custody_tempdir();
        let id_s = load_or_create_transport_key(&dir.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        let sk_r = random_secret();
        let id_r = *sk_r.public().as_bytes();
        let root = MeshRoot::generate();
        let with_r = snapshot_bytes(&root, 1, &[(id_s, DEV_S), (id_r, DEV_R)], &[]);
        let without_r = snapshot_bytes(&root, 2, &[(id_s, DEV_S)], &[DEV_R]);

        // R keeps running on the list that still names it, as a removed
        // machine would.
        let r = Arc::new(
            IrohTransport::bind_local(
                sk_r,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(Arc::new(RwLock::new(set_from(
                    &with_r,
                    &root.root_public_sec1(),
                )))),
            )
            .await
            .unwrap()
            .0,
        );
        let _causes = spawn_close_reporter(r.clone());

        let on_disk = if file == 1 { &with_r } else { &without_r };
        let paths = write_paths(dir.path(), &root, on_disk);
        if kept {
            std::fs::write(dir.path().join(KEPT), &without_r).unwrap();
        }
        let mut cfg = config(
            &paths,
            inert_keepalive(),
            vec![StaticPeer {
                id: id_r,
                relay_url: None,
                hints: r.bound_sockets(),
            }],
        );
        cfg.kept_list = Some(KeptList {
            path: dir.path().join(KEPT),
            installs: watch::channel(None).0,
        });
        let (mut tap, sup) = start_tapped(cfg).await;
        let (epoch, member) = {
            let set = sup.core.authorized.read().unwrap();
            (set.epoch(), set.contains(&id_r))
        };
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));
        let registered = tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                match tap.recv().await {
                    Some(TapEvent::Registered { peer, .. }) if peer == id_r => return,
                    Some(_) => {}
                    None => std::future::pending::<()>().await,
                }
            }
        })
        .await
        .is_ok();
        token.cancel();
        run.await.unwrap();
        (epoch, member, registered)
    }

    /// A machine that the kept list removed stays out, though the file still
    /// names it. The first two cases hold the rig honest: R is reachable and is
    /// taken when nothing removed it, and a removal in the file holds.
    #[tokio::test]
    async fn a_machine_the_kept_list_removed_stays_out_at_a_start() {
        assert_eq!(
            start_and_watch(1, false).await,
            (1, true, true),
            "INSTRUMENT: with no removal R is a member and is connected"
        );
        assert_eq!(
            start_and_watch(2, false).await,
            (2, false, false),
            "CONTROL: a removal in the seat's own file holds"
        );
        assert_eq!(
            start_and_watch(1, true).await,
            (2, false, false),
            "(epoch, R is a member, R was connected) after the start"
        );
    }

    /// A seat started on `file` and `kept`: its supervisor, the events of the
    /// start, and what it sent to be kept.
    struct ListRig {
        dir: tempfile::TempDir,
        sup: MeshSupervisor,
        events: mpsc::UnboundedReceiver<MeshEvent>,
        installs: watch::Receiver<Option<Vec<u8>>>,
    }

    impl ListRig {
        async fn start(root: &MeshRoot, file: Option<&[u8]>, kept: Option<&[u8]>) -> Self {
            let dir = custody_tempdir();
            let paths = write_paths(dir.path(), root, file.unwrap_or_default());
            if file.is_none() {
                std::fs::remove_file(&paths.snapshot).unwrap();
            }
            crate::create_mesh_dir(&dir.path().join("mesh")).unwrap();
            if let Some(kept) = kept {
                std::fs::write(dir.path().join(KEPT), kept).unwrap();
            }
            let (events_tx, events) = mpsc::unbounded_channel();
            let (tx, installs) = watch::channel(None);
            let mut cfg = config(&paths, inert_keepalive(), vec![]);
            cfg.events = Some(events_tx);
            cfg.kept_list = Some(KeptList {
                path: dir.path().join(KEPT),
                installs: tx,
            });
            let sup = MeshSupervisor::start(cfg).await.unwrap();
            Self {
                dir,
                sup,
                events,
                installs,
            }
        }

        fn epoch(&self) -> u64 {
            self.sup.core.authorized.read().unwrap().epoch()
        }

        /// The rows so far: `(kind, source)`, with a refusal's reason.
        fn rows(&mut self) -> Vec<(String, &'static str)> {
            drain_events(&mut self.events)
                .into_iter()
                .filter_map(|ev| match ev {
                    MeshEvent::SnapshotInstalled { epoch, source, .. } => {
                        Some((format!("installed {epoch}"), source))
                    }
                    MeshEvent::SnapshotRejected { reason, source, .. } => Some((reason, source)),
                    MeshEvent::PeerRemoved { .. } => None,
                })
                .collect()
        }

        fn sent(&mut self) -> Option<Vec<u8>> {
            self.installs.borrow_and_update().clone()
        }
    }

    /// One list per call, with a member no other call names, so two lists of
    /// one epoch differ.
    fn list(root: &MeshRoot, epoch: u64) -> Vec<u8> {
        snapshot_bytes(
            root,
            epoch,
            &[(
                *random_secret().public().as_bytes(),
                "00000000-0000-4000-8000-0000000000e7",
            )],
            &[],
        )
    }

    /// The start's table (release-readiness t13/215): what counts, whose list
    /// it is, what is written to the audit feed, and whether the kept file is
    /// replaced.
    #[tokio::test]
    async fn a_start_takes_the_newest_list_the_root_signed() {
        let (root, other) = (MeshRoot::generate(), MeshRoot::generate());
        let (one, two, two_again) = (list(&root, 1), list(&root, 2), list(&root, 2));
        // An old root's list, its epoch far higher: signature before number.
        let foreign = list(&other, 9);
        let damaged = &two[..two.len() / 2];
        // What a person reads, but for the paths.
        const NEWER: &str = "is newer than";
        const UNSIGNED: &str = "the member list this machine kept is not signed by its mesh root";
        const SAME_NUMBER: &str = "holds another member list with the same number (2) as the kept \
                                   one; the kept one is used. Sign a newer list to settle it";
        // (case, file, kept, epoch, installed from, refused from, replaced, said)
        type Case<'a> = (
            &'a str,
            Option<&'a [u8]>,
            Option<&'a [u8]>,
            u64,
            Option<&'a str>,
            &'a [&'a str],
            bool,
            Option<&'a str>,
        );
        #[rustfmt::skip]
        let cases: [Case<'_>; 13] = [
            ("no kept list", Some(&one), None, 1, Some("file"), &[], true, None),
            ("neither", None, None, 0, None, &[], false, None),
            ("kept newer", Some(&one), Some(&two), 2, Some("kept"), &[], false, Some(NEWER)),
            ("kept older", Some(&two), Some(&one), 2, Some("file"), &[], true, None),
            ("the same bytes", Some(&two), Some(&two), 2, Some("file"), &[], false, None),
            ("one number, two lists", Some(&two_again), Some(&two), 2, Some("kept"), &[], false, Some(SAME_NUMBER)),
            ("no file", None, Some(&two), 2, Some("kept"), &[], false, None),
            ("kept of an old root", Some(&one), Some(&foreign), 1, Some("file"), &["kept"], true, Some(UNSIGNED)),
            ("kept damaged", Some(&one), Some(damaged), 1, Some("file"), &["kept"], false, Some(UNSIGNED)),
            ("kept empty", Some(&one), Some(&[]), 1, Some("file"), &["kept"], false, Some(UNSIGNED)),
            ("file of another root", Some(&foreign), Some(&two), 2, Some("kept"), &["file"], false, None),
            ("file damaged", Some(damaged), Some(&one), 1, Some("kept"), &["file"], false, None),
            ("neither signed", Some(damaged), Some(&foreign), 0, None, &["file", "kept"], false, Some(UNSIGNED)),
        ];
        for (case, file, kept, epoch, installed, refused, replaced, said) in cases {
            let logged = crate::carrier::testing::Warns::default();
            let mut rig = {
                let _guard = tracing::subscriber::set_default(logged.clone());
                ListRig::start(&root, file, kept).await
            };
            assert_eq!(rig.epoch(), epoch, "{case}: the list that counts");
            let rows = rig.rows();
            let of = |installs: bool| {
                rows.iter()
                    .filter(|(what, _)| what.starts_with("installed") == installs)
                    .map(|(_, source)| *source)
                    .collect::<Vec<_>>()
            };
            assert_eq!(of(true), Vec::from_iter(installed), "{case}: {rows:?}");
            assert_eq!(of(false), refused, "{case}: {rows:?}");
            assert_eq!(rig.sent().is_some(), replaced, "{case}: the kept file");
            // Exactly the one line expected, and in every other case none.
            let lines: Vec<_> = logged.said();
            let about: Vec<_> = lines.iter().filter(|l| l.contains("member list")).collect();
            assert_eq!(
                about.len(),
                usize::from(said.is_some()),
                "{case}: {about:?}"
            );
            assert!(
                about
                    .iter()
                    .all(|line| line.contains(said.unwrap_or_default())),
                "{case}: {about:?}"
            );
            // The file by name; the way out only where that file stands.
            if said == Some(UNSIGNED) {
                let kept_file = rig.dir.path().join(KEPT).display().to_string();
                assert!(about[0].contains(&kept_file), "{case}: {about:?}");
                assert_eq!(
                    about[0].contains("stop proxd, put the newest signed member list at"),
                    kept != Some(&foreign[..]),
                    "{case}: {about:?}"
                );
            }
        }
    }

    /// An older `snapshot_path` the start passed over is not offered at the
    /// first poll either: a normal restart writes no refusal row. A file the
    /// root did not sign still writes its one.
    #[tokio::test]
    async fn an_older_file_beside_a_newer_kept_list_is_never_refused_aloud() {
        let root = MeshRoot::generate();
        let (one, two) = (list(&root, 1), list(&root, 2));
        let mut rig = ListRig::start(&root, Some(&one), Some(&two)).await;
        for _ in 0..3 {
            rig.sup.core.on_tick(Some(one.clone()), now_unix());
        }
        assert_eq!(rig.rows(), [("installed 2".into(), "kept")]);

        let bad = b"not a list".to_vec();
        let mut rig = ListRig::start(&root, Some(&bad), Some(&two)).await;
        for _ in 0..3 {
            rig.sup.core.on_tick(Some(bad.clone()), now_unix());
        }
        let rows = rig.rows();
        assert_eq!(rows.len(), 2, "one refusal, one install: {rows:?}");
        assert_eq!((rows[0].1, rows[1].1), ("file", "kept"));
    }

    /// The newest signed list is refused by the gate (two members share an
    /// endpoint until one certificate ends): the seat starts with no members,
    /// and no older list gets in from any source for the whole run. The same
    /// list installs once the clock admits it.
    #[tokio::test]
    async fn a_refused_newest_list_never_lets_an_older_one_in() {
        let root = MeshRoot::generate();
        let now = now_unix();
        let shared = *random_secret().public().as_bytes();
        let two = root
            .sign_snapshot(
                2,
                &[
                    cert_expiring(
                        &root,
                        shared,
                        "00000000-0000-4000-8000-0000000000e8",
                        now + 86_400,
                    ),
                    cert_expiring(
                        &root,
                        shared,
                        "00000000-0000-4000-8000-0000000000e9",
                        now + 600,
                    ),
                ],
                &[],
            )
            .unwrap()
            .encode_to_vec();
        let one = list(&root, 1);
        for (case, file, kept) in [
            ("the kept list", Some(&one[..]), Some(&two[..])),
            ("the file", Some(&two[..]), Some(&one[..])),
        ] {
            let logged = crate::carrier::testing::Warns::default();
            let mut rig = {
                let _guard = tracing::subscriber::set_default(logged.clone());
                ListRig::start(&root, file, kept).await
            };
            let said = logged.said();
            assert!(
                said.iter().any(|line| line
                    .starts_with("the newest member list (number 2) was refused: verify: ")
                    && line.contains("starts with no members and does not use an older list")),
                "{case}: {said:?}"
            );
            assert_eq!(rig.epoch(), 0, "{case}: no members, not the older list");
            assert!(rig.sup.core.authorized.read().unwrap().is_empty(), "{case}");
            assert_eq!(rig.sent(), None, "{case}: the kept file stands");
            rig.rows();

            let older = InstallDisposition::RollbackRefused {
                current: 2,
                candidate: 1,
            };
            assert_eq!(
                rig.sup
                    .core
                    .try_install(&one, SnapshotSource::Coordinator, now),
                older,
                "{case}: from a coordinator that is behind"
            );
            let (reply, mut answer) = oneshot::channel();
            rig.sup.core.on_event(Event::InboundPublish {
                bytes: one.clone(),
                reply,
            });
            assert_eq!(answer.try_recv().unwrap(), older, "{case}: published");
            // Other bytes, or the poll would take them as already seen.
            rig.sup.core.on_tick(Some(list(&root, 1)), now);
            assert_eq!(rig.epoch(), 0, "{case}: a rewritten snapshot_path");
            let refused = "rollback_refused: current=2 candidate=1";
            assert_eq!(
                rig.rows(),
                [
                    (refused.into(), "coordinator"),
                    (refused.into(), "publish"),
                    (refused.into(), "file"),
                ],
                "{case}"
            );

            assert!(
                rig.sup
                    .core
                    .try_install(&two, SnapshotSource::Coordinator, now + 3600)
                    .installed(),
                "{case}: the same list, once one certificate has ended"
            );
            assert_eq!((rig.epoch(), rig.sent()), (2, Some(two.clone())), "{case}");
        }
    }

    /// Every list the seat installs is sent to be kept, whatever way it came,
    /// and a refused one is not.
    #[tokio::test]
    async fn every_installed_list_is_kept_whatever_way_it_came() {
        let root = MeshRoot::generate();
        let lists: Vec<_> = (1..=4).map(|epoch| list(&root, epoch)).collect();
        let mut rig = ListRig::start(&root, Some(&lists[0]), None).await;
        assert_eq!(rig.sent().as_ref(), Some(&lists[0]), "the file, at start");
        let now = now_unix();
        rig.sup.core.on_tick(Some(lists[1].clone()), now);
        assert_eq!(rig.sent().as_ref(), Some(&lists[1]), "the file, at a poll");
        rig.sup.core.on_event(Event::CoordinatorSnapshot {
            bytes: lists[2].clone(),
        });
        assert_eq!(rig.sent().as_ref(), Some(&lists[2]), "a coordinator");
        let (reply, _answer) = oneshot::channel();
        rig.sup.core.on_event(Event::InboundPublish {
            bytes: lists[3].clone(),
            reply,
        });
        assert_eq!(rig.sent().as_ref(), Some(&lists[3]), "a publish");
        rig.sup.core.on_event(Event::CoordinatorSnapshot {
            bytes: lists[0].clone(),
        });
        assert_eq!(rig.sent().as_ref(), Some(&lists[3]), "a refused one is not");
    }

    /// A kept file that is there but cannot be read refuses the start: going
    /// on without it could bring a removed machine back. The text names the
    /// safe way out before the file is removed.
    #[tokio::test]
    async fn an_unreadable_kept_list_refuses_the_start_and_says_what_to_do() {
        let root = MeshRoot::generate();
        let rig = ListRig::start(&root, Some(&list(&root, 1)), None).await;
        let kept = rig.dir.path().join(KEPT);
        // A folder at the name cannot be read as a file on any system.
        std::fs::create_dir(&kept).unwrap();
        let paths = Paths {
            root_pub: rig.dir.path().join("root-pub.sec1"),
            snapshot: rig.dir.path().join("snapshot.bin"),
            key: rig.dir.path().join("mesh/transport.key"),
        };
        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.kept_list = Some(KeptList {
            path: kept.clone(),
            installs: watch::channel(None).0,
        });
        let Err(refused) = MeshSupervisor::start(cfg).await else {
            panic!("started without the list it could not read");
        };
        assert!(
            matches!(refused, MeshStartError::KeptList { .. }),
            "{refused}"
        );
        let said = refused.to_string();
        assert!(said.starts_with(&kept.display().to_string()), "{said}");
        let safe_way = format!(
            "First put the newest signed member list at {}, then remove this file and start \
             again.",
            paths.snapshot.display()
        );
        assert!(said.ends_with(&safe_way), "{said}");
    }

    /// The one-gate arbitration table: exact sequences, exact outcomes,
    /// exact source attribution — asserted on the MeshEvent feed exactly as
    /// the daemon's audit pump consumes it (the proptest sibling below
    /// covers breadth).
    #[tokio::test]
    async fn one_gate_arbitrates_both_sources_and_feeds_the_audit_events() {
        let dir = custody_tempdir();
        let key_path = dir.path().join("mesh/transport.key");
        let id_a = load_or_create_transport_key(&key_path)
            .unwrap()
            .endpoint_id();
        let root = MeshRoot::generate();
        let members = [(id_a, "00000000-0000-4000-8000-0000000000da")];
        let snap = |e: u64, revoke: bool| {
            let revoked: &[&str] = if revoke {
                &["00000000-0000-4000-8000-0000000000da"]
            } else {
                &[]
            };
            snapshot_bytes(&root, e, &members, revoked)
        };
        let paths = write_paths(dir.path(), &root, &snap(1, false));
        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
        cfg.events = Some(ev_tx);
        let (mut tap, mut sup) = start_tapped(cfg).await;
        // start() installed epoch 1 from the file — the feed carries it
        // (the tap does not; it attaches after start).
        assert!(matches!(
            ev_rx.try_recv(),
            Ok(MeshEvent::SnapshotInstalled {
                epoch: 1,
                members: 1,
                source: "file",
                ..
            })
        ));

        // Coordinator delivers 3: installs. File rewrites to 2: refused
        // (rollback), set kept. Coordinator replays 3 BYTE-IDENTICAL: the
        // silent AlreadyCurrent arm (byzantion/5.4 — no event, not a
        // rollback). The SAME bytes are replayed, never a re-mint: a mint
        // stamps `now_unix()` into `not_after`, so a re-mint across a second
        // boundary is different bytes. Equal epoch with DIFFERENT bytes: still refused
        // (publishing a change requires a new epoch). File jumps to 5:
        // installs — the gate is source-blind, the epoch decides.
        // Then the coordinator delivers 6 REVOKING dev-a (peer_removed,
        // once) and 7 with dev-a still revoked (NO second peer_removed —
        // once per peer per epoch means once per DEPARTURE, not per epoch
        // it stays gone).
        let snap3 = snap(3, false);
        sup.core.on_event(Event::CoordinatorSnapshot {
            bytes: snap3.clone(),
        });
        sup.core.on_tick(Some(snap(2, false)), now_unix());
        assert_eq!(
            sup.core
                .try_install(&snap3, SnapshotSource::Coordinator, now_unix()),
            InstallDisposition::AlreadyCurrent { epoch: 3 },
            "byte-identical re-delivery is the silent idempotent arm"
        );
        sup.core.on_event(Event::CoordinatorSnapshot {
            bytes: snap(3, true),
        });
        sup.core.on_tick(Some(snap(5, false)), now_unix());
        sup.core.on_event(Event::CoordinatorSnapshot {
            bytes: snap(6, true),
        });
        sup.core.on_event(Event::CoordinatorSnapshot {
            bytes: snap(7, true),
        });

        let mut installs = Vec::new();
        while let Ok(ev) = tap.try_recv() {
            if let TapEvent::SnapshotInstalled { epoch, source } = ev {
                installs.push((epoch, source));
            }
        }
        assert_eq!(
            installs,
            vec![
                (3, "coordinator"),
                (5, "file"),
                (6, "coordinator"),
                (7, "coordinator")
            ]
        );

        // The audit feed, in order: installs, rejections (reasons the pump
        // records verbatim), and EXACTLY ONE removal for dev-a.
        let mut feed = Vec::new();
        while let Ok(ev) = ev_rx.try_recv() {
            feed.push(ev);
        }
        let authority = root.root_public_sec1();
        assert_eq!(
            feed,
            vec![
                MeshEvent::SnapshotInstalled {
                    epoch: 3,
                    members: 1,
                    authority_key_sec1: authority.clone(),
                    source: "coordinator",
                },
                MeshEvent::SnapshotRejected {
                    reason: "rollback_refused: current=3 candidate=2".into(),
                    source: "file",
                    suppressed: 0,
                },
                MeshEvent::SnapshotRejected {
                    reason: "rollback_refused: current=3 candidate=3".into(),
                    source: "coordinator",
                    suppressed: 0,
                },
                MeshEvent::SnapshotInstalled {
                    epoch: 5,
                    members: 1,
                    authority_key_sec1: authority.clone(),
                    source: "file",
                },
                MeshEvent::SnapshotInstalled {
                    epoch: 6,
                    members: 0,
                    authority_key_sec1: authority.clone(),
                    source: "coordinator",
                },
                MeshEvent::PeerRemoved {
                    peer: id_a,
                    epoch: 6,
                },
                MeshEvent::SnapshotInstalled {
                    epoch: 7,
                    members: 0,
                    authority_key_sec1: authority,
                    source: "coordinator",
                },
            ],
            "exact feed incl. ONCE-per-departure peer_removed"
        );
        assert_eq!(
            sup.core
                .installed
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .epoch,
            7,
            "the retained snapshot tracks the gate"
        );

        // A garbage candidate feeds a decode rejection.
        sup.core.on_event(Event::CoordinatorSnapshot {
            bytes: b"garbage".to_vec(),
        });
        assert!(matches!(
            ev_rx.try_recv(),
            Ok(MeshEvent::SnapshotRejected {
                source: "coordinator",
                ref reason,
                suppressed: 0,
            }) if reason.starts_with("decode: ")
        ));
    }

    /// M8/R27 — the emission bound at the SHARED gate.
    ///
    /// Pre-fix, `install_snapshot` emitted one `SnapshotRejected` per refused
    /// candidate on every arm, and two of the three sources are remote-driven
    /// and unbounded (`coordinator::session` re-polls on every server-pushed
    /// `Notify`; `coord_server::serve_conn` serves one dispatch per stream
    /// forever). Since `proxenos-daemon`'s `audit_pump` turns each event into
    /// one hash-chained SQLite row and nothing in proxenos-audit/-store ever
    /// prunes, that is a permanent disk fill at wire rate.
    ///
    /// Three properties, all deterministic (tick-driven, no wall clock):
    /// identical garbage costs ONE row however often it is re-sent; distinct
    /// garbage is capped per source between ticks; the sources have
    /// independent budgets.
    #[tokio::test]
    async fn rejection_rows_are_bounded_per_source_and_deduped_at_the_gate() {
        let dir = custody_tempdir();
        let key_path = dir.path().join("mesh/transport.key");
        let id_a = load_or_create_transport_key(&key_path)
            .unwrap()
            .endpoint_id();
        let root = MeshRoot::generate();
        let members = [(id_a, "00000000-0000-4000-8000-0000000000da")];
        let paths = write_paths(dir.path(), &root, &snapshot_bytes(&root, 1, &members, &[]));
        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
        cfg.events = Some(ev_tx);
        let (_tap, mut sup) = start_tapped(cfg).await;
        // Drain the boot install.
        while ev_rx.try_recv().is_ok() {}

        fn drain(rx: &mut mpsc::UnboundedReceiver<MeshEvent>) -> Vec<(&'static str, u32)> {
            let mut rejects = Vec::new();
            while let Ok(ev) = rx.try_recv() {
                if let MeshEvent::SnapshotRejected {
                    source, suppressed, ..
                } = ev
                {
                    rejects.push((source, suppressed));
                }
            }
            rejects
        }

        // (1) The SAME garbage, 50 times, all on the coordinator source.
        for _ in 0..50 {
            sup.core
                .try_install(b"garbage-alpha", SnapshotSource::Coordinator, now_unix());
        }
        assert_eq!(
            drain(&mut ev_rx),
            vec![("coordinator", 0)],
            "identical garbage is ONE chain row however often it is re-sent"
        );

        // (2) DISTINCT garbage cannot outrun the memo: the per-tick budget
        //     caps it, and the first row after the flood carries the rolled-up
        //     suppressed count so the chain never under-reports silently.
        //     Tick first so the whole budget is available and the cap is the
        //     asserted number rather than a leftover.
        sup.core.on_tick(None, now_unix());
        for i in 0..50u32 {
            sup.core.try_install(
                format!("garbage-{i}").as_bytes(),
                SnapshotSource::Coordinator,
                now_unix(),
            );
        }
        let rows = drain(&mut ev_rx);
        assert_eq!(
            rows.len(),
            REJECTION_ROWS_PER_SOURCE_PER_TICK as usize,
            "at most one budget's worth of rows between two ticks, got {rows:?}"
        );
        assert_eq!(
            rows[0],
            ("coordinator", 49),
            "the first row carries the 49 identical re-sends suppressed in (1)"
        );

        // (3) The budget is PER SOURCE: the coordinator flood above left the
        //     publish source untouched.
        sup.core
            .try_install(b"garbage-publish", SnapshotSource::Publish, now_unix());
        assert_eq!(drain(&mut ev_rx), vec![("publish", 0)]);

        // (4) The refill is the supervisor tick, so the bound is the poll
        //     interval rather than the attacker's send rate.
        sup.core.try_install(
            b"garbage-post-flood",
            SnapshotSource::Coordinator,
            now_unix(),
        );
        assert!(
            drain(&mut ev_rx).is_empty(),
            "the coordinator budget is still spent before the tick"
        );
        sup.core.on_tick(None, now_unix());
        sup.core.try_install(
            b"garbage-after-tick",
            SnapshotSource::Coordinator,
            now_unix(),
        );
        assert_eq!(
            drain(&mut ev_rx),
            vec![("coordinator", 47)], // 46 from the flood + garbage-post-flood
            "the tick refills, and the row reports everything suppressed since"
        );
    }

    /// The throttle's own table — the arms the gate test cannot isolate.
    #[test]
    fn rejection_throttle_memo_and_budget_table() {
        let mut t = RejectionThrottle::default();
        // First refusal emits; an identical one is silent and does NOT spend
        // budget (so a stuck coordinator never exhausts it).
        assert_eq!(
            t.admit(SnapshotSource::Coordinator, b"a", "verify: x"),
            Emission::Emit { suppressed: 0 }
        );
        for _ in 0..1000 {
            assert_eq!(
                t.admit(SnapshotSource::Coordinator, b"a", "verify: x"),
                Emission::Silent
            );
        }
        // Same bytes, DIFFERENT reason is a different fact and emits.
        assert_eq!(
            t.admit(SnapshotSource::Coordinator, b"a", "decode: x"),
            Emission::Emit { suppressed: 1000 }
        );
        // Spend the rest of the budget on distinct candidates, then starve.
        for i in 0..(REJECTION_ROWS_PER_SOURCE_PER_TICK - 2) {
            assert!(matches!(
                t.admit(SnapshotSource::Coordinator, &[i as u8], "verify: x"),
                Emission::Emit { .. }
            ));
        }
        assert_eq!(
            t.admit(SnapshotSource::Coordinator, b"zzz", "verify: x"),
            Emission::Silent
        );
        // A refill restores the budget but NOT the suppressed tally, which
        // belongs to the next emitted row.
        t.refill();
        assert_eq!(
            t.admit(SnapshotSource::Coordinator, b"yyy", "verify: x"),
            Emission::Emit { suppressed: 1 }
        );
    }

    // ---- byzantion/5.4: the embedded coordinator ----

    /// A deterministic core over an already-bound transport (the sweep-race
    /// idiom, factored for the 5.4 register/publish tests).
    fn det_core(
        transport: Arc<IrohTransport>,
        authorized: Arc<RwLock<AuthorizedSet>>,
        root_pub: Vec<u8>,
        local_id: MeshId,
        events: Option<mpsc::UnboundedSender<MeshEvent>>,
    ) -> SupervisorCore {
        let (tx, rx) = mpsc::channel(64);
        drop(rx); // leaf sends are `let _` — nothing under test consumes
        SupervisorCore {
            transport,
            registrar: Registrar::detached(),
            authorized,
            root_pub,
            policy: VerifierPolicy::AllowDevSoftware,
            keepalive: inert_keepalive(),
            static_peers: vec![],
            local_id,
            rejection_throttle: Mutex::new(RejectionThrottle::default()),
            directory: BTreeMap::new(),
            coord: None,
            coord_clients: HashMap::new(),
            static_coordinator_ids: HashSet::new(),
            lapse_reported: LapseReported::default(),
            services: vec![],
            poll_interval: Duration::from_millis(50),
            coord_shutdown: None,
            installed: Arc::new(RwLock::new(InstalledSnapshot::default())),
            ceiling: Arc::new(RwLock::new(RelayCeiling::default())),
            relay_selection: None,
            relay_ops: mpsc::unbounded_channel().0,
            relay_transport_bound: false,
            relay_map_belief: vec![],
            relay_auth: None,
            relay_auth_bound: None,
            last_rebind_at: 0,
            managed_suffixes: vec![],
            relay_health: HashMap::new(),
            forced_refresh_at: HashMap::new(),
            entitlement_refresh: None,
            stripped_hint_warned: HashSet::new(),
            events,
            stoa_handler: None,
            inference_handler: None,
            ssh_handler: None,
            ssh_agent_handler: None,
            agent_slots: HashMap::new(),
            inference_rooms: Default::default(),
            agent_dial_flights: AgentDialFlights::default(),
            capability_key: None,
            capability_key_path: PathBuf::new(),
            registry: HashMap::new(),
            last_presence: HashMap::new(),
            coordinator_sessions: HashSet::new(),
            redial: HashMap::new(),
            last_snapshot_bytes: None,
            reevaluate_refused: Mutex::new(None),
            snapshot_floor: 0,
            keep_installs: None,
            next_conn_id: 1,
            tx,
            tasks: JoinSet::new(),
            tap: None,
            serving_started: Arc::default(),
        }
    }

    // ---- release-readiness T8.3: the ceiling heal (operator ruling D-c) ----

    const CEILING_SECS: u64 = proxenos_mesh_cert::MEMBER_CERT_MAX_REMAINING_LIFE_SECS
        + proxenos_mesh_cert::MEMBER_CERT_CLOCK_SKEW_SECS;

    /// A det core with an event feed, over a freshly bound transport.
    async fn heal_rig() -> (
        SupervisorCore,
        Arc<RwLock<AuthorizedSet>>,
        MeshRoot,
        MeshId,
        mpsc::UnboundedReceiver<MeshEvent>,
    ) {
        let sk = random_secret();
        let id_self = *sk.public().as_bytes();
        let root = MeshRoot::generate();
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let (ev_tx, ev_rx) = mpsc::unbounded_channel();
        let core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            Some(ev_tx),
        );
        (core, authorized, root, id_self, ev_rx)
    }

    fn cert_expiring(
        root: &MeshRoot,
        id: MeshId,
        dev: &str,
        not_after: u64,
    ) -> proxenos_mesh_cert::DeviceCert {
        let mut p = member_payload(id, dev);
        p.not_after_unix = not_after;
        root.mint(p).unwrap()
    }

    fn drain_events(rx: &mut mpsc::UnboundedReceiver<MeshEvent>) -> Vec<MeshEvent> {
        std::iter::from_fn(|| rx.try_recv().ok()).collect()
    }

    /// The D-c pin: a seat behind the signer by more than S refuses a cert,
    /// then admits it once its clock moves — from the SAME installed bytes,
    /// at the SAME epoch, audited as `snapshot_installed{source=reevaluate}`.
    #[tokio::test]
    async fn a_ceiling_drop_heals_on_the_same_bytes_without_a_new_epoch() {
        let (mut core, authorized, root, id_self, mut ev) = heal_rig().await;
        let id_b = *random_secret().public().as_bytes();
        let now = now_unix();
        let certs = [
            cert_expiring(
                &root,
                id_self,
                "00000000-0000-4000-8000-0000000000e1",
                now + 30 * 86_400,
            ),
            // An hour past the ceiling at `now`: the signer's clock leads ours.
            cert_expiring(
                &root,
                id_b,
                "00000000-0000-4000-8000-0000000000e2",
                now + CEILING_SECS + 3600,
            ),
        ];
        let snap = root.sign_snapshot(1, &certs, &[]).unwrap().encode_to_vec();
        assert!(
            core.try_install(&snap, SnapshotSource::File, now)
                .installed()
        );
        assert!(
            !authorized.read().unwrap().contains(&id_b),
            "refused at install"
        );
        drain_events(&mut ev);

        // Not yet due: nothing re-verifies, nothing is emitted.
        core.reevaluate(now + 3599);
        assert!(!authorized.read().unwrap().contains(&id_b));
        assert!(drain_events(&mut ev).is_empty());

        // The clock reaches the cert's final N1 + S: admitted.
        core.reevaluate(now + 3600);
        assert!(authorized.read().unwrap().contains(&id_b), "healed");
        assert_eq!(authorized.read().unwrap().epoch(), 1, "no new epoch");
        assert_eq!(
            core.installed.read().unwrap().bytes.as_deref(),
            Some(snap.as_slice()),
            "the same installed bytes"
        );
        assert_eq!(core.installed.read().unwrap().epoch, 1);
        assert_eq!(
            drain_events(&mut ev),
            vec![MeshEvent::SnapshotInstalled {
                epoch: 1,
                members: 2,
                authority_key_sec1: root.root_public_sec1(),
                source: "reevaluate",
            }]
        );

        // Healed: no drop left, so later ticks never re-verify.
        core.reevaluate(now + 7200);
        assert!(drain_events(&mut ev).is_empty());
    }

    /// Consequence (a): the heal rebuilds at the new clock, so a cert that
    /// EXPIRED since the install drops in the same pass (`PeerRemoved`, the
    /// once-per-peer-per-epoch diff) — the set a fresh boot builds.
    #[tokio::test]
    async fn a_heal_also_drops_a_cert_that_expired_since_the_install() {
        let (mut core, authorized, root, id_self, mut ev) = heal_rig().await;
        let (id_a, id_b) = (
            *random_secret().public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let now = now_unix();
        let certs = [
            cert_expiring(
                &root,
                id_self,
                "00000000-0000-4000-8000-0000000000e1",
                now + 30 * 86_400,
            ),
            cert_expiring(
                &root,
                id_a,
                "00000000-0000-4000-8000-0000000000e3",
                now + 60,
            ),
            cert_expiring(
                &root,
                id_b,
                "00000000-0000-4000-8000-0000000000e2",
                now + CEILING_SECS + 3600,
            ),
        ];
        let snap = root.sign_snapshot(1, &certs, &[]).unwrap().encode_to_vec();
        assert!(
            core.try_install(&snap, SnapshotSource::File, now)
                .installed()
        );
        assert!(authorized.read().unwrap().contains(&id_a));
        drain_events(&mut ev);

        core.reevaluate(now + 3600);
        let set = authorized.read().unwrap().clone();
        assert!(set.contains(&id_b) && !set.contains(&id_a));
        assert_eq!(
            drain_events(&mut ev),
            vec![
                MeshEvent::SnapshotInstalled {
                    epoch: 1,
                    members: 2,
                    authority_key_sec1: root.root_public_sec1(),
                    source: "reevaluate",
                },
                MeshEvent::PeerRemoved {
                    peer: id_a,
                    epoch: 1
                },
            ]
        );
    }

    /// Scoped to ceiling drops: a cert dropped for any other reason stays
    /// dropped until a newer epoch, whatever the clock does.
    #[tokio::test]
    async fn a_non_ceiling_drop_stays_sticky() {
        let (mut core, authorized, root, id_self, mut ev) = heal_rig().await;
        let id_b = *random_secret().public().as_bytes();
        let now = now_unix();
        let certs = [
            cert_expiring(
                &root,
                id_self,
                "00000000-0000-4000-8000-0000000000e1",
                now + 30 * 86_400,
            ),
            cert_expiring(&root, id_b, "00000000-0000-4000-8000-0000000000e2", now - 1),
        ];
        let snap = root.sign_snapshot(1, &certs, &[]).unwrap().encode_to_vec();
        assert!(
            core.try_install(&snap, SnapshotSource::File, now)
                .installed()
        );
        drain_events(&mut ev);
        for t in [now, now + 3600, now + CEILING_SECS, now + 10 * CEILING_SECS] {
            core.reevaluate(t);
        }
        assert!(!authorized.read().unwrap().contains(&id_b));
        assert!(drain_events(&mut ev).is_empty());
    }

    /// Consequence (d): a healed cert that collides on a binding refuses the
    /// whole rebuild; the seat keeps its installed set and never retries
    /// those bytes, so a refusal costs one WARN and one rejected row, not one
    /// per tick.
    #[tokio::test]
    async fn a_refused_heal_keeps_the_set_and_is_not_retried() {
        let (mut core, authorized, root, id_self, mut ev) = heal_rig().await;
        let shared = *random_secret().public().as_bytes();
        let now = now_unix();
        let certs = [
            cert_expiring(
                &root,
                id_self,
                "00000000-0000-4000-8000-0000000000e1",
                now + 30 * 86_400,
            ),
            cert_expiring(
                &root,
                shared,
                "00000000-0000-4000-8000-0000000000e3",
                now + 30 * 86_400,
            ),
            // The same EndpointId under a second device_uuid, over the
            // ceiling: dropped (not a refusal) at install.
            cert_expiring(
                &root,
                shared,
                "00000000-0000-4000-8000-0000000000e4",
                now + CEILING_SECS + 3600,
            ),
        ];
        let snap = root.sign_snapshot(1, &certs, &[]).unwrap().encode_to_vec();
        assert!(
            core.try_install(&snap, SnapshotSource::File, now)
                .installed()
        );
        let before = authorized.read().unwrap().len();
        drain_events(&mut ev);

        core.reevaluate(now + 3600);
        assert_eq!(*core.reevaluate_refused.lock().unwrap(), Some(1));
        assert_eq!(authorized.read().unwrap().len(), before, "set kept");
        assert!(authorized.read().unwrap().ceiling_heal_due(now + 3600));
        // ONE rejected row (operator ruling, 2026-10-21), outside the R27
        // budget; the latch keeps it to one per epoch (below).
        match drain_events(&mut ev).as_slice() {
            [
                MeshEvent::SnapshotRejected {
                    reason,
                    source: "reevaluate",
                    suppressed: 0,
                },
            ] => assert!(reason.starts_with("verify: "), "{reason}"),
            other => panic!("expected one reevaluate rejection row, got {other:?}"),
        }

        // The latch, not the bytes, stops the retry: even installed bytes
        // that WOULD rebuild cleanly at this epoch are never re-verified
        // once the epoch's heal has refused.
        let clean = [
            cert_expiring(
                &root,
                id_self,
                "00000000-0000-4000-8000-0000000000e1",
                now + 30 * 86_400,
            ),
            cert_expiring(
                &root,
                shared,
                "00000000-0000-4000-8000-0000000000e4",
                now + CEILING_SECS + 3600,
            ),
        ];
        core.installed.write().unwrap().bytes =
            Some(root.sign_snapshot(1, &clean, &[]).unwrap().encode_to_vec());
        core.reevaluate(now + 3600);
        // `len` alone cannot tell: the clean rebuild also has `before`
        // members. A run heal would leave nothing ceiling-dropped.
        assert_eq!(authorized.read().unwrap().len(), before, "never retried");
        assert!(authorized.read().unwrap().ceiling_heal_due(now + 3600));
        assert!(drain_events(&mut ev).is_empty());

        // A newer install clears the latch (its own set decides afresh).
        let certs2 = [
            cert_expiring(
                &root,
                id_self,
                "00000000-0000-4000-8000-0000000000e1",
                now + 30 * 86_400,
            ),
            cert_expiring(
                &root,
                shared,
                "00000000-0000-4000-8000-0000000000e3",
                now + 30 * 86_400,
            ),
        ];
        let snap2 = root.sign_snapshot(2, &certs2, &[]).unwrap().encode_to_vec();
        assert!(
            core.try_install(&snap2, SnapshotSource::File, now)
                .installed()
        );
        assert!(!authorized.read().unwrap().ceiling_heal_due(u64::MAX));
    }

    /// The heal's rebuild can REMOVE a member (a cert that expired since the
    /// install); the serving directory must stop listing it at once, not at
    /// the next epoch.
    #[tokio::test]
    async fn a_heal_prunes_a_removed_member_from_the_serving_directory() {
        let (mut core, authorized, root, id_self, mut ev) = heal_rig().await;
        let id_b = *random_secret().public().as_bytes();
        let id_c = *random_secret().public().as_bytes();
        let now = now_unix();
        let certs = [
            cert_expiring(
                &root,
                id_self,
                "00000000-0000-4000-8000-0000000000e1",
                now + 30 * 86_400,
            ),
            // Live at install, expired by the heal.
            cert_expiring(
                &root,
                id_b,
                "00000000-0000-4000-8000-0000000000e2",
                now + 60,
            ),
            // Over the ceiling at install, due by the heal.
            cert_expiring(
                &root,
                id_c,
                "00000000-0000-4000-8000-0000000000e3",
                now + CEILING_SECS + 3600,
            ),
        ];
        core.coord = Some(Arc::new(CoordServerState::new(
            root.root_public_sec1(),
            authorized.clone(),
            core.installed.clone(),
        )));
        let snap = root.sign_snapshot(1, &certs, &[]).unwrap().encode_to_vec();
        assert!(
            core.try_install(&snap, SnapshotSource::File, now)
                .installed()
        );
        drain_events(&mut ev);
        let coord = core.coord.clone().unwrap();
        coord
            .directory_publish(
                id_b,
                crate::coord::NodeAddr {
                    endpoint_id: id_b.to_vec(),
                    services: vec![],
                    relay_url: None,
                    published_at_unix: 1,
                },
            )
            .unwrap();
        let listed = |id: MeshId| {
            coord
                .directory_list()
                .iter()
                .any(|e| e.endpoint_id.as_slice() == id.as_slice())
        };
        assert!(listed(id_b));

        core.reevaluate(now + 3600);
        assert!(authorized.read().unwrap().contains(&id_c), "healed");
        assert!(!authorized.read().unwrap().contains(&id_b), "expired");
        assert!(!listed(id_b), "pruned with the heal, not at the next epoch");
        assert!(listed(id_self), "own entry re-seeded after the prune");
    }

    /// The skew guard: installed bytes whose epoch is not the installed set's
    /// refuse the heal (latched, set kept, no row: an internal defect) rather than
    /// installing a different epoch outside the gate.
    #[tokio::test]
    async fn a_heal_refuses_installed_bytes_of_another_epoch() {
        let (mut core, authorized, root, id_self, mut ev) = heal_rig().await;
        let id_b = *random_secret().public().as_bytes();
        let now = now_unix();
        let certs = [
            cert_expiring(
                &root,
                id_self,
                "00000000-0000-4000-8000-0000000000e1",
                now + 30 * 86_400,
            ),
            cert_expiring(
                &root,
                id_b,
                "00000000-0000-4000-8000-0000000000e2",
                now + CEILING_SECS + 3600,
            ),
        ];
        let snap1 = root.sign_snapshot(1, &certs, &[]).unwrap().encode_to_vec();
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now)
                .installed()
        );
        drain_events(&mut ev);
        core.installed.write().unwrap().bytes =
            Some(root.sign_snapshot(2, &certs, &[]).unwrap().encode_to_vec());

        core.reevaluate(now + 3600);
        assert_eq!(*core.reevaluate_refused.lock().unwrap(), Some(1));
        assert_eq!(authorized.read().unwrap().epoch(), 1);
        assert!(!authorized.read().unwrap().contains(&id_b));
        assert!(
            drain_events(&mut ev).is_empty(),
            "an internal skew writes no row"
        );
    }

    /// The production tick passes the REAL clock (release-readiness T8
    /// D2(b)): the tick test above injects `now`, so this scrape pins the one
    /// call site that supplies it. Comment lines are dropped first.
    #[test]
    fn the_run_loop_ticks_at_the_real_clock() {
        let code: String = include_str!("supervisor.rs")
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let arms: Vec<&str> = code
            .split(concat!("_ = ticker", ".tick() => {"))
            .skip(1)
            // To the next arm, not the first `}`: the tick arm's custody read
            // (gortyn/phase-8, A8-02) holds blocks of its own.
            .map(|arm| {
                &arm[..arm
                    .find(concat!("ev = rx", ".recv()"))
                    .expect("the next arm follows")]
            })
            .collect();
        let [arm] = arms.as_slice() else {
            panic!("one run-loop tick arm, got {}", arms.len());
        };
        assert!(
            arm.contains(concat!("core.on_tick(bytes, ", "now_unix());")),
            "the run loop ticks without the real clock:{arm}"
        );
    }

    /// The tick wiring, on the tick's own clock: a cert an hour past the
    /// ceiling at install is admitted by `on_tick` once that clock reaches
    /// it — no new bytes, no new epoch, no wall-clock window.
    #[tokio::test]
    async fn the_tick_heals_once_its_clock_admits() {
        let (mut core, authorized, root, id_self, _ev) = heal_rig().await;
        let id_b = *random_secret().public().as_bytes();
        let now = now_unix();
        let certs = [
            cert_expiring(
                &root,
                id_self,
                "00000000-0000-4000-8000-0000000000e1",
                now + 30 * 86_400,
            ),
            cert_expiring(
                &root,
                id_b,
                "00000000-0000-4000-8000-0000000000e2",
                now + CEILING_SECS + 3600,
            ),
        ];
        let snap = root.sign_snapshot(1, &certs, &[]).unwrap().encode_to_vec();
        core.on_tick(Some(snap.clone()), now);
        assert_eq!(authorized.read().unwrap().epoch(), 1, "the tick installed");
        assert!(
            !authorized.read().unwrap().contains(&id_b),
            "over the ceiling"
        );
        core.on_tick(Some(snap.clone()), now + 3599);
        assert!(!authorized.read().unwrap().contains(&id_b), "not yet due");
        core.on_tick(Some(snap), now + 3600);
        assert!(
            authorized.read().unwrap().contains(&id_b),
            "healed by the tick"
        );
        assert_eq!(authorized.read().unwrap().epoch(), 1);
    }

    /// The re-evaluate builds exactly the set a fresh install of the same
    /// bytes builds at the same clock: the heal, an expiry since the install,
    /// and a revocation all agree with `from_snapshot` at that clock.
    #[tokio::test]
    async fn a_reevaluate_equals_a_fresh_install_of_the_same_bytes() {
        let (mut core, authorized, root, id_self, _ev) = heal_rig().await;
        let ids: Vec<MeshId> = (0..3)
            .map(|_| *random_secret().public().as_bytes())
            .collect();
        let now = now_unix();
        let certs = [
            cert_expiring(
                &root,
                id_self,
                "00000000-0000-4000-8000-0000000000e1",
                now + 30 * 86_400,
            ),
            // Healed.
            cert_expiring(
                &root,
                ids[0],
                "00000000-0000-4000-8000-0000000000e2",
                now + CEILING_SECS + 3600,
            ),
            // Expires before the re-evaluate.
            cert_expiring(
                &root,
                ids[1],
                "00000000-0000-4000-8000-0000000000e3",
                now + 60,
            ),
            // Revoked: dropped by both.
            cert_expiring(
                &root,
                ids[2],
                "00000000-0000-4000-8000-0000000000e4",
                now + 30 * 86_400,
            ),
        ];
        let snap = root
            .sign_snapshot(1, &certs, &["00000000-0000-4000-8000-0000000000e4"])
            .unwrap()
            .encode_to_vec();
        assert!(
            core.try_install(&snap, SnapshotSource::File, now)
                .installed()
        );
        assert!(core.reevaluate(now + 3600).installed());

        let fresh = AuthorizedSet::from_snapshot(
            &SignedSnapshot::decode(snap.as_slice()).unwrap(),
            &root.root_public_sec1(),
            now + 3600,
            core.policy,
        )
        .unwrap();
        let healed = authorized.read().unwrap().clone();
        let members = |set: &AuthorizedSet| {
            let mut v: Vec<MeshId> = set.member_ids().copied().collect();
            v.sort_unstable();
            v
        };
        assert_eq!(members(&healed), members(&fresh));
        assert_eq!(members(&healed).len(), 2, "self + the healed cert");
        assert_eq!(healed.epoch(), fresh.epoch());
        assert_eq!(
            healed.ceiling_heal_due(u64::MAX),
            fresh.ceiling_heal_due(u64::MAX)
        );
    }

    /// The re-evaluate is reachable only with the INSTALLED bytes: equal-epoch
    /// NEW bytes stay refused by install-iff-greater while a heal is due, and
    /// the heal that follows is the installed bytes', not the offer's.
    #[tokio::test]
    async fn equal_epoch_new_bytes_stay_refused_while_a_heal_is_due() {
        let (mut core, authorized, root, id_self, _ev) = heal_rig().await;
        let (id_b, id_c) = (
            *random_secret().public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let now = now_unix();
        let own = cert_expiring(
            &root,
            id_self,
            "00000000-0000-4000-8000-0000000000e1",
            now + 30 * 86_400,
        );
        let over = cert_expiring(
            &root,
            id_b,
            "00000000-0000-4000-8000-0000000000e2",
            now + CEILING_SECS + 3600,
        );
        let snap = root
            .sign_snapshot(1, &[own.clone(), over.clone()], &[])
            .unwrap()
            .encode_to_vec();
        assert!(
            core.try_install(&snap, SnapshotSource::File, now)
                .installed()
        );
        let other = root
            .sign_snapshot(
                1,
                &[
                    own,
                    over,
                    cert_expiring(
                        &root,
                        id_c,
                        "00000000-0000-4000-8000-0000000000e3",
                        now + 30 * 86_400,
                    ),
                ],
                &[],
            )
            .unwrap()
            .encode_to_vec();
        assert!(authorized.read().unwrap().ceiling_heal_due(now + 3600));
        assert_eq!(
            core.try_install(&other, SnapshotSource::Coordinator, now + 3600),
            InstallDisposition::RollbackRefused {
                current: 1,
                candidate: 1
            }
        );
        assert!(!authorized.read().unwrap().contains(&id_b));
        assert!(core.reevaluate(now + 3600).installed());
        let set = authorized.read().unwrap().clone();
        assert!(set.contains(&id_b) && !set.contains(&id_c));
        assert_eq!(
            core.installed.read().unwrap().bytes.as_deref(),
            Some(snap.as_slice())
        );
    }

    /// register()'s coord routing (byzantion/5.4): serving-off closes
    /// `coord-not-served` (fail closed, the stoa idiom); serving-on registers
    /// `ConnKind::Coord` and the epoch sweep covers it like everything
    /// else; the unknown-ALPN arm is unchanged.
    #[tokio::test]
    async fn register_routes_coord_fail_closed_and_the_sweep_covers_it() {
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let snap2 = snapshot_bytes(
            &root,
            2,
            &members,
            &["00000000-0000-4000-8000-0000000000dd"],
        );
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed(),
            "the epoch-1 base install"
        );

        // Serving OFF: fail closed, never registered.
        let off = StubConn::with_alpn(id_d, COORD_ALPN);
        core.register_stub(Arc::new(off.clone()), Direction::TheyDialed);
        assert_eq!(
            off.closes(),
            vec![(CLOSE_PROTOCOL_ERROR, b"coord-not-served".to_vec())]
        );
        assert!(!core.registry.contains_key(&id_d));

        // The unknown-ALPN arm stays (still the fail-closed arm for
        // genuinely unknown ALPNs).
        let bogus = StubConn::with_alpn(id_d, b"proxenos/bogus/1");
        core.register_stub(Arc::new(bogus.clone()), Direction::TheyDialed);
        assert_eq!(
            bogus.closes(),
            vec![(CLOSE_PROTOCOL_ERROR, b"unexpected-alpn".to_vec())]
        );
        assert!(!core.registry.contains_key(&id_d));

        // Serving ON: registered as Coord; the revoking install's sweep
        // closes it by the SAME path as every other kind.
        core.coord = Some(Arc::new(CoordServerState::new(
            root.root_public_sec1(),
            authorized.clone(),
            core.installed.clone(),
        )));
        let on = StubConn::with_alpn(id_d, COORD_ALPN);
        core.register_stub(Arc::new(on.clone()), Direction::TheyDialed);
        assert!(on.closes().is_empty(), "a member's coord conn registers");
        assert!(
            core.registry
                .get(&id_d)
                .is_some_and(|v| v.iter().any(|c| c.kind == ConnKind::Coord)),
            "routed to ConnKind::Coord"
        );
        core.on_tick(Some(snap2), now_unix());
        assert_eq!(on.closes(), vec![(CLOSE_REVOKED, b"revoked".to_vec())]);
        assert!(!core.registry.contains_key(&id_d));
    }

    // ---- gortyn/4.1: the proxenos/ssh-agent/1 tenant ----

    /// A serving-side [`crate::ssh_agent::SshAgentHandler`] whose retention answer
    /// is scripted per key. The open verdict is never reached in these
    /// tests: `register()` is called directly, so no stream is ever served.
    struct StubAgent {
        /// Keys this handler still retains. Anything else loses coverage.
        retained: std::sync::Mutex<HashSet<String>>,
    }

    impl StubAgent {
        fn retaining(keys: &[&str]) -> Arc<Self> {
            Arc::new(Self {
                retained: std::sync::Mutex::new(keys.iter().map(|k| (*k).to_string()).collect()),
            })
        }
        fn revoke(&self, key: &str) {
            self.retained.lock().unwrap().remove(key);
        }
    }

    #[async_trait::async_trait]
    impl crate::ssh_agent::SshAgentHandler for StubAgent {
        async fn open(
            &self,
            _peer: MeshId,
            _set: AuthorizedSet,
            _open: crate::ssh_agent::AgentOpen,
        ) -> crate::ssh_agent::AgentOpenVerdict {
            crate::ssh_agent::AgentOpenVerdict::Refused {
                reason: "stub".into(),
            }
        }
        fn retains_key(
            &self,
            _peer: MeshId,
            _set: &AuthorizedSet,
            key_fp: &str,
            _now: u64,
        ) -> bool {
            self.retained.lock().unwrap().contains(key_fp)
        }
    }

    /// gortyn/4.1 P4-1: `proxenos/ssh-agent/1` binds FAIL-CLOSED — offered iff an
    /// `SshAgentHandler` is configured, and never otherwise. The outside-in twin
    /// of `register_routes_agent_fail_closed_inbound_and_registers_the_outbound_dial_leg`:
    /// this one proves what reaches `start()`'s offer list, that one proves
    /// the routing arm.
    ///
    /// The handler-OFF leg is the load-bearing half, and it runs against a
    /// supervisor with EVERY other conditional service ON — stoa, inference,
    /// coord and ssh — so a refusal cannot be "this supervisor refuses
    /// everything", and an offer mis-gated on any OTHER service's condition
    /// is caught. The serving-on leg is a second supervisor, because the
    /// offer list is fixed at `start()`.
    #[tokio::test]
    async fn agent_alpn_binds_fail_closed_on_a_configured_handler() {
        let dir = custody_tempdir();
        let id_s = load_or_create_transport_key(&dir.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        let root = MeshRoot::generate();
        let sk_c = random_secret();
        let id_c = *sk_c.public().as_bytes();
        let members = [
            (id_s, "00000000-0000-4000-8000-0000000000a5"),
            (id_c, "00000000-0000-4000-8000-0000000000ac"),
        ];
        let snapshot = snapshot_bytes(&root, 1, &members, &[]);
        let paths = write_paths(dir.path(), &root, &snapshot);
        let authorized = Arc::new(RwLock::new(set_from(&snapshot, &root.root_public_sec1())));

        // ---- leg 1: NO agent handler, every other service ON.
        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.stoa_handler = Some(StubHandler::new());
        cfg.inference_handler = Some(Arc::new(StubInference));
        cfg.ssh_handler = Some(Arc::new(StubSsh {
            admit: false,
            retain: true,
        }));
        cfg.serve_coordinator = true;
        cfg.ssh_agent_handler = None;
        let off = MeshSupervisor::start(cfg).await.unwrap();
        let off_hints = off.bound_sockets();
        let off_id = off.local_id();
        let shutdown = CancellationToken::new();
        let off_run = tokio::spawn(off.run(shutdown.clone()));

        let client = IrohTransport::bind_local(
            sk_c.clone(),
            vec![crate::SSH_AGENT_ALPN.to_vec()],
            AdmissionHook::new(authorized.clone()),
        )
        .await
        .unwrap()
        .0;
        let refused = tokio::time::timeout(
            Duration::from_secs(10),
            client.dial_for_test(off_id, &off_hints, crate::SSH_AGENT_ALPN),
        )
        .await
        .expect("the dial must not hang");
        assert!(
            refused.is_err(),
            "an unconfigured agent tenant must be UNREACHABLE, not merely refusing: {:?}",
            refused.map(|c| c.alpn())
        );
        shutdown.cancel();
        let _ = tokio::time::timeout(Duration::from_secs(10), off_run).await;
        drop(client);

        // ---- leg 2: the handler configured, nothing else.
        let dir2 = custody_tempdir();
        let id_s2 = load_or_create_transport_key(&dir2.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        let members2 = [
            (id_s2, "00000000-0000-4000-8000-0000000000a6"),
            (id_c, "00000000-0000-4000-8000-0000000000ac"),
        ];
        let snapshot2 = snapshot_bytes(&root, 1, &members2, &[]);
        let paths2 = write_paths(dir2.path(), &root, &snapshot2);
        let authorized2 = Arc::new(RwLock::new(set_from(&snapshot2, &root.root_public_sec1())));
        let mut cfg2 = config(&paths2, inert_keepalive(), vec![]);
        cfg2.ssh_agent_handler = Some(StubAgent::retaining(&[]));
        let on = MeshSupervisor::start(cfg2).await.unwrap();
        let on_hints = on.bound_sockets();
        let on_id = on.local_id();
        let shutdown2 = CancellationToken::new();
        let on_run = tokio::spawn(on.run(shutdown2.clone()));

        let client2 = IrohTransport::bind_local(
            sk_c,
            vec![crate::SSH_AGENT_ALPN.to_vec()],
            AdmissionHook::new(authorized2),
        )
        .await
        .unwrap()
        .0;
        let conn = tokio::time::timeout(
            Duration::from_secs(10),
            client2.dial_for_test(on_id, &on_hints, crate::SSH_AGENT_ALPN),
        )
        .await
        .expect("the dial must not hang")
        .expect("a configured agent tenant is reachable");
        assert_eq!(conn.alpn(), crate::SSH_AGENT_ALPN);
        shutdown2.cancel();
        let _ = tokio::time::timeout(Duration::from_secs(10), on_run).await;
    }

    /// stoa (owed release-readiness t13/104): no seat offers the fleet
    /// operations' former ALPN. A dial on the literal `proxenos/a2a/1` fails at
    /// ALPN negotiation, before any frame, against a supervisor with EVERY
    /// conditional service ON, so the refusal is the literal's and not a
    /// supervisor that refuses everything. Spelled as a literal because no
    /// constant names it any more.
    #[tokio::test]
    async fn a_seat_refuses_the_unbound_a2a_literal() {
        a_seat_with_every_service_refuses(b"proxenos/a2a/1").await;
    }

    /// stoa (owed release-readiness t13/104): after the ssh-agent rename no
    /// seat offers the retired `proxenos/agent/1`, the ssh-agent tenant
    /// included: the same refusal at negotiation as the unbound a2a literal.
    #[tokio::test]
    async fn a_seat_refuses_the_renamed_agent_literal() {
        a_seat_with_every_service_refuses(b"proxenos/agent/1").await;
    }

    /// A seat with every conditional service on (stoa, inference, ssh, coord
    /// and the ssh-agent tenant) refuses a member's dial on `literal` at ALPN
    /// negotiation, after serving that member stoa.
    async fn a_seat_with_every_service_refuses(literal: &[u8]) {
        let name = String::from_utf8_lossy(literal).into_owned();
        let dir = custody_tempdir();
        let id_s = load_or_create_transport_key(&dir.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        let root = MeshRoot::generate();
        let sk_c = random_secret();
        let id_c = *sk_c.public().as_bytes();
        let members = [
            (id_s, "00000000-0000-4000-8000-0000000000b7"),
            (id_c, "00000000-0000-4000-8000-0000000000b8"),
        ];
        let snapshot = snapshot_bytes(&root, 1, &members, &[]);
        let paths = write_paths(dir.path(), &root, &snapshot);
        let authorized = Arc::new(RwLock::new(set_from(&snapshot, &root.root_public_sec1())));

        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.stoa_handler = Some(StubHandler::new());
        cfg.inference_handler = Some(Arc::new(StubInference));
        cfg.ssh_handler = Some(Arc::new(StubSsh {
            admit: false,
            retain: true,
        }));
        cfg.serve_coordinator = true;
        cfg.ssh_agent_handler = Some(StubAgent::retaining(&[]));
        let sup = MeshSupervisor::start(cfg).await.unwrap();
        let hints = sup.bound_sockets();
        let id = sup.local_id();
        let shutdown = CancellationToken::new();
        let run = tokio::spawn(sup.run(shutdown.clone()));

        let client = IrohTransport::bind_local(
            sk_c,
            vec![PRESENCE_ALPN.to_vec()],
            AdmissionHook::new(authorized),
        )
        .await
        .unwrap()
        .0;
        // Liveness first: the seat serves stoa to this member, so the refusal
        // below is not an accept loop that was not yet polled.
        let served = tokio::time::timeout(
            Duration::from_secs(10),
            client.dial_for_test(id, &hints, crate::STOA_ALPN),
        )
        .await
        .expect("the dial must not hang");
        assert!(served.is_ok(), "the seat serves stoa to a member");
        drop(served);

        let refused = tokio::time::timeout(
            Duration::from_secs(10),
            client.dial_for_test(id, &hints, literal),
        )
        .await
        .expect("the dial must not hang");
        assert!(
            refused.is_err(),
            "{name} must be refused at negotiation: {:?}",
            refused.map(|c| c.alpn())
        );
        shutdown.cancel();
        let _ = tokio::time::timeout(Duration::from_secs(10), run).await;
    }

    /// gortyn/4.1 P4-1 + P4-7: `register()`'s agent routing. Serving OFF
    /// refuses the INBOUND leg `agent-not-served`; the OUTBOUND leg
    /// registers `Serving::Nothing` regardless of the handler (the
    /// inference/ssh `Direction::WeDialed` exemption's third instance: a
    /// dialer-only seat has no handler and its dial-leg connections must
    /// still be supervised); serving ON registers `ConnKind::SshAgent` inbound
    /// with an EMPTY record set; and the per-peer CONNECTION bound closes an
    /// excess connection `agent-connection-limit` WITHOUT registering it,
    /// leaving the peer's existing connections untouched.
    ///
    /// This family's shape does NOT prove the sweep clause's scoping — every
    /// assertion in it concerns the kind under test. That obligation is
    /// `the_agent_sweep_kills_a_coverage_lost_agent_conn_and_spares_every_other_kind`'s.
    #[tokio::test]
    async fn register_routes_agent_fail_closed_inbound_and_registers_the_outbound_dial_leg() {
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );

        // Every OTHER conditional service ON (P4-1's handler-off condition,
        // future/0140): the agent arm's refusal cannot then be "this core
        // refuses everything", and an arm mis-gated on another service's
        // handler registers instead of refusing.
        core.stoa_handler = serve(StubHandler::new());
        core.inference_handler = serve(Arc::new(StubInference));
        core.ssh_handler = serve(Arc::new(StubSsh {
            admit: false,
            retain: true,
        }));
        core.coord = Some(Arc::new(CoordServerState::new(
            root.root_public_sec1(),
            core.authorized.clone(),
            core.installed.clone(),
        )));

        // Serving OFF: the inbound leg is refused, fail-closed.
        let inbound = StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN);
        core.register_stub(Arc::new(inbound.clone()), Direction::TheyDialed);
        assert_eq!(
            inbound.closes(),
            vec![(CLOSE_PROTOCOL_ERROR, b"agent-not-served".to_vec())]
        );
        assert!(!core.registry.contains_key(&id_d));

        // The dial leg registers with NO handler.
        let outbound = StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN);
        core.register_stub(Arc::new(outbound.clone()), Direction::WeDialed);
        assert!(
            outbound.closes().is_empty(),
            "the outbound dial leg registers without a serving handler"
        );
        let dial_entry = core.registry[&id_d]
            .iter()
            .find(|c| c.kind == ConnKind::SshAgent)
            .expect("the dial leg routed to ConnKind::SshAgent");
        assert_eq!(dial_entry.direction, Direction::WeDialed);
        assert!(
            dial_entry.served_keys.is_empty(),
            "an outbound entry never carries served keys"
        );
        assert!(
            !core.agent_slots.contains_key(&id_d),
            "an outbound entry serves no streams, so it allocates no slot counter"
        );

        // Serving ON: the inbound leg registers, with an empty record set.
        core.ssh_agent_handler = serve(StubAgent::retaining(&[]));
        let serving = StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN);
        core.register_stub(Arc::new(serving.clone()), Direction::TheyDialed);
        assert!(
            serving.closes().is_empty(),
            "a member's agent conn registers"
        );
        let entry = core.registry[&id_d]
            .iter()
            .find(|c| c.kind == ConnKind::SshAgent && c.direction == Direction::TheyDialed)
            .expect("routed to ConnKind::SshAgent");
        assert!(entry.served_keys.is_empty());
        assert!(
            core.agent_slots.contains_key(&id_d),
            "a serving registration allocates the peer's slot counter"
        );

        // ---- P4-7, the CONNECTION bound. Fill it, then prove the excess
        // connection is closed WITHOUT registering and that the peer's
        // existing connections are untouched.
        let mut held = Vec::new();
        while core.registry[&id_d]
            .iter()
            .filter(|c| c.kind == ConnKind::SshAgent && c.direction == Direction::TheyDialed)
            .count()
            < crate::ssh_agent::AGENT_PEER_CONNECTION_LIMIT
        {
            let extra = StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN);
            core.register_stub(Arc::new(extra.clone()), Direction::TheyDialed);
            assert!(
                extra.closes().is_empty(),
                "a connection under the bound registers"
            );
            held.push(extra);
        }
        let at_bound = core.registry[&id_d].len();
        let over = StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN);
        let registered = core.register_stub(Arc::new(over.clone()), Direction::TheyDialed);
        assert!(!registered, "an over-bound connection is never registered");
        assert_eq!(
            over.closes(),
            vec![(CLOSE_PROTOCOL_ERROR, b"agent-connection-limit".to_vec())],
            "the connection bound refuses at REGISTRATION, with its own reason"
        );
        assert_eq!(
            core.registry[&id_d].len(),
            at_bound,
            "the registry is unchanged: a registration refusal, not a stream refusal"
        );
        for kept in &held {
            assert!(
                kept.closes().is_empty(),
                "the peer's existing connections and their streams are untouched"
            );
        }
        // Their STREAMS too (future/0140): an agent connection's streams end
        // `mesh_closed` when the seat cancels its token, with no close issued,
        // so an unclosed connection alone does not prove its streams stand.
        for entry in core.registry[&id_d]
            .iter()
            .filter(|c| c.kind == ConnKind::SshAgent)
        {
            assert!(
                !entry.seat_closing.is_cancelled(),
                "a registration refusal must not end the peer's existing streams"
            );
        }
        // An OUTBOUND connection is still admitted at the bound: the cap
        // counts serving connections only.
        let dial_again = StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN);
        core.register_stub(Arc::new(dial_again.clone()), Direction::WeDialed);
        assert!(
            dial_again.closes().is_empty(),
            "the connection bound is serving-direction only"
        );
    }

    /// gortyn/4.1 P4-1, "`ConnKind::SshAgent` ... appended and frozen by
    /// literal" (future/0140). A `ConnKind` renders nowhere — no string, no
    /// discriminant, no ordering — so the one literal that names a kind is
    /// the ALPN `register()` routes to it. `alpn_registry_literals_are_frozen`
    /// freezes the constants, and every routing test names them BY constant;
    /// this freezes the route by the wire bytes themselves, for every kind,
    /// so the appended agent literal lands on `ConnKind::SshAgent` and no earlier
    /// literal moved.
    #[tokio::test]
    async fn every_alpn_literal_routes_to_its_frozen_kind() {
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        core.ssh_agent_handler = serve(StubAgent::retaining(&[]));
        core.stoa_handler = serve(StubHandler::new());
        core.inference_handler = serve(Arc::new(StubInference));
        core.ssh_handler = serve(Arc::new(StubSsh {
            admit: false,
            retain: true,
        }));
        core.coord = Some(Arc::new(CoordServerState::new(
            root.root_public_sec1(),
            core.authorized.clone(),
            core.installed.clone(),
        )));

        let table: [(&[u8], ConnKind); 6] = [
            (b"proxenos/presence/1", ConnKind::Presence),
            (b"proxenos/stoa/1", ConnKind::Stoa),
            (b"proxenos/inference/1", ConnKind::Inference),
            (b"proxenos/coord/1", ConnKind::Coord),
            (b"proxenos/ssh/1", ConnKind::Ssh),
            (b"proxenos/ssh-agent/1", ConnKind::SshAgent),
        ];
        for (literal, kind) in table {
            let name = String::from_utf8_lossy(literal).into_owned();
            let conn = StubConn::with_alpn(id_d, literal);
            assert!(
                core.register_stub(Arc::new(conn.clone()), Direction::TheyDialed),
                "{name}: a member's connection registers: {:?}",
                conn.closes()
            );
            let newest = core.registry[&id_d]
                .iter()
                .max_by_key(|c| c.id)
                .expect("the entry just registered");
            assert_eq!(
                newest.kind, kind,
                "{name}: the wire literal routes to its frozen kind"
            );
        }

        // stoa (owed t13/104): the two former literals route to NO kind. A
        // literal reaches `register()` only if something offered it, and then
        // it closes unread like any other unexpected ALPN.
        for literal in [b"proxenos/a2a/1".as_slice(), b"proxenos/agent/1"] {
            let name = String::from_utf8_lossy(literal).into_owned();
            let dropped = StubConn::with_alpn(id_d, literal);
            assert!(
                !core.register_stub(Arc::new(dropped.clone()), Direction::TheyDialed),
                "{name} must not register"
            );
            assert_eq!(
                dropped.closes(),
                vec![(CLOSE_PROTOCOL_ERROR, b"unexpected-alpn".to_vec())],
                "{name} closes unread"
            );
        }
    }

    /// gortyn/4.6 review F-72: `proxenos/ssh-agent/1` publishes NO directory
    /// string (rules/mesh.md). The one exact services assertion elsewhere
    /// runs with no agent handler, so a push gated on `ssh_agent_handler` would
    /// have passed it. Here a seat that SERVES the agent tenant (and ssh,
    /// its sibling) must still publish presence alone.
    #[tokio::test]
    async fn a_seat_serving_the_agent_tenant_publishes_no_agent_service() {
        let dir = custody_tempdir();
        let id_s = load_or_create_transport_key(&dir.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        let root = MeshRoot::generate();
        let snap1 = snapshot_bytes(
            &root,
            1,
            &[(id_s, "00000000-0000-4000-8000-0000000000d4")],
            &[],
        );
        let paths = write_paths(dir.path(), &root, &snap1);
        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.ssh_agent_handler = Some(StubAgent::retaining(&[]));
        cfg.ssh_handler = Some(Arc::new(StubSsh {
            admit: false,
            retain: true,
        }));
        let (_tap, sup) = start_tapped(cfg).await;
        assert_eq!(
            sup.core.services,
            vec![crate::PRESENCE_SERVICE.to_string()],
            "a served agent (or ssh) tenant adds no directory string"
        );
    }

    /// gortyn/4.6 review F-25: cold agent dials are single-flight per peer.
    /// Three simultaneous first crossings to a peer with no cached
    /// connection spawn ONE dial leg; the other two park. When the leg's
    /// candidate registers, the parked dials re-run and find it cached. When
    /// a cold leg settles WITHOUT registering (it failed), its parked dials
    /// dial in parallel, unparked. Without the flight, three legs would dial
    /// three connections and the key-holding seat would refuse the extras.
    #[tokio::test]
    async fn cold_agent_dials_are_single_flight_per_peer() {
        const D: &str = "00000000-0000-4000-8000-0000000000dd";
        let setup = async || {
            let sk = random_secret();
            let (id_self, id_d) = (
                *sk.public().as_bytes(),
                *random_secret().public().as_bytes(),
            );
            let root = MeshRoot::generate();
            let members = [(id_self, "00000000-0000-4000-8000-00000000d5e1"), (id_d, D)];
            let snap1 = snapshot_bytes(&root, 1, &members, &[]);
            let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
            let transport = Arc::new(
                IrohTransport::bind_local(
                    sk,
                    vec![PRESENCE_ALPN.to_vec()],
                    AdmissionHook::new(authorized.clone()),
                )
                .await
                .unwrap()
                .0,
            );
            let mut core = det_core(
                transport,
                authorized.clone(),
                root.root_public_sec1(),
                id_self,
                None,
            );
            assert!(
                core.try_install(&snap1, SnapshotSource::File, now_unix())
                    .installed()
            );
            (core, id_d)
        };
        let dial = |core: &mut SupervisorCore| {
            let (reply, rx) = oneshot::channel();
            core.on_event(Event::AgentDial {
                peer_device_uuid: D.into(),
                open: crate::ssh_agent::AgentOpen {
                    correlation_id: "11111111-1111-4111-8111-111111111111".into(),
                    principal: None,
                },
                stale: None,
                reply,
            });
            rx
        };

        // The flight registers: the parked dials are released onto it.
        let (mut core, id_d) = setup().await;
        let before = core.tasks.len();
        let replies: Vec<_> = (0..3).map(|_| dial(&mut core)).collect();
        assert_eq!(core.tasks.len(), before + 1, "ONE cold dial leg for three");
        assert_eq!(core.agent_dial_flights.by_peer[&id_d].1.len(), 2);
        let (registered, selected) = oneshot::channel();
        core.on_event(Event::AgentOutbound {
            conn: core.dialed(Arc::new(StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN))),
            stale: None,
            registered,
        });
        assert!(selected.await.unwrap().is_some(), "the candidate registers");
        assert!(
            !core.agent_dial_flights.by_peer.contains_key(&id_d),
            "a registered canonical ends the flight and releases what parked"
        );
        // RELEASED means re-run, not dropped: every reply is still owed by a
        // live dial leg (a dropped parked dial would read Closed here).
        for mut rx in replies {
            assert!(
                matches!(rx.try_recv(), Err(oneshot::error::TryRecvError::Empty)),
                "a parked dial's reply must be carried by a re-run leg, never dropped"
            );
        }

        // The flight fails: the parked dials go in parallel.
        let (mut core, id_d) = setup().await;
        let replies: Vec<_> = (0..3).map(|_| dial(&mut core)).collect();
        let flight = core.agent_dial_flights.by_peer[&id_d].0;
        let before = core.tasks.len();
        core.on_event(Event::AgentDialSettled { peer: id_d, flight });
        assert!(!core.agent_dial_flights.by_peer.contains_key(&id_d));
        assert_eq!(
            core.tasks.len(),
            before + 2,
            "each parked dial gets its own leg once the flight has failed"
        );
        // A stale settle (an older flight) must not release a newer one.
        let _more: Vec<_> = (0..2).map(|_| dial(&mut core)).collect();
        let newer = core.agent_dial_flights.by_peer[&id_d].0;
        core.on_event(Event::AgentDialSettled { peer: id_d, flight });
        assert_eq!(core.agent_dial_flights.by_peer[&id_d].0, newer);
        assert_eq!(core.agent_dial_flights.by_peer[&id_d].1.len(), 1);
        drop(replies);
    }

    /// A core whose one other member has a cached outbound agent connection
    /// that opens streams and never answers on them, with the loop's queue in
    /// the test's hands.
    struct SilentAgentRig {
        core: SupervisorCore,
        id_d: MeshId,
        root: MeshRoot,
        silent: SeededConn,
        silent_conn: Arc<dyn MeshConn>,
        /// The far ends of the silent streams: dropping them ends the streams.
        far: Vec<tokio::io::DuplexStream>,
        rx: mpsc::Receiver<Event>,
    }

    impl SilentAgentRig {
        const STREAMS: usize = 6;
        const RELAY: &str = "https://127.0.0.1:9092";

        fn silent_conn(id_d: MeshId) -> (SeededConn, Vec<tokio::io::DuplexStream>) {
            let (near, far): (Vec<_>, Vec<_>) = (0..Self::STREAMS)
                .map(|_| {
                    let (near, far) = tokio::io::duplex(1 << 12);
                    (
                        Box::new(PlainMeshStream::new(near)) as Box<dyn MeshStream>,
                        far,
                    )
                })
                .unzip();
            (SeededConn::with_alpn(id_d, SSH_AGENT_ALPN, near), far)
        }

        /// `target` is the member's own transport key.
        async fn new(target: &iroh::SecretKey) -> Self {
            let sk = random_secret();
            let id_self = *sk.public().as_bytes();
            let id_d = *target.public().as_bytes();
            let root = MeshRoot::generate();
            let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
            let transport = Arc::new(
                IrohTransport::bind_local(
                    sk,
                    vec![SSH_AGENT_ALPN.to_vec()],
                    AdmissionHook::new(authorized.clone()),
                )
                .await
                .unwrap()
                .0,
            );
            let mut core = det_core(
                transport,
                authorized,
                root.root_public_sec1(),
                id_self,
                None,
            );
            let (tx, rx) = mpsc::channel(64);
            core.tx = tx;
            let (silent, far) = Self::silent_conn(id_d);
            let silent_conn: Arc<dyn MeshConn> = Arc::new(silent.clone());
            let mut rig = Self {
                core,
                id_d,
                root,
                silent,
                silent_conn: silent_conn.clone(),
                far,
                rx,
            };
            rig.install(1, &[("fsn1", Self::RELAY)]);
            assert!(rig.core.register_stub(silent_conn, Direction::WeDialed));
            rig
        }

        fn install(&mut self, epoch: u64, relays: &[(&str, &str)]) {
            let members = [
                (self.core.local_id, registration_order::SELF_UUID),
                (self.id_d, registration_order::TARGET_UUID),
            ];
            let snapshot = snapshot_bytes_with_relays(&self.root, epoch, &members, relays);
            assert!(
                self.core
                    .try_install(&snapshot, SnapshotSource::File, now_unix())
                    .installed()
            );
        }

        /// One request into the loop, as the client sends it (`stale` unset)
        /// or as a `reuse` leg sends it back.
        fn request(
            &mut self,
            stale: Option<Arc<dyn MeshConn>>,
        ) -> oneshot::Receiver<crate::ssh_agent::AgentDialReply> {
            let (reply, rx) = oneshot::channel();
            self.core.on_event(Event::AgentDial {
                peer_device_uuid: registration_order::TARGET_UUID.into(),
                open: crate::ssh_agent::AgentOpen {
                    correlation_id: "a-test".into(),
                    principal: None,
                },
                stale,
                reply,
            });
            rx
        }

        /// The next event a leg sent the loop, not yet given to it.
        async fn next(&mut self) -> Event {
            tokio::time::timeout(Duration::from_secs(60), self.rx.recv())
                .await
                .expect("a leg sends the loop an event within the bound")
                .expect("the core holds a sender")
        }

        /// Streams opened on the silent connection so far.
        fn opened(&self) -> usize {
            Self::STREAMS - self.silent.streams.lock().unwrap().len()
        }

        fn still_registered(&self) -> bool {
            self.silent.closes.lock().unwrap().is_empty()
                && self
                    .core
                    .live_dialed_agent(self.id_d)
                    .is_some_and(|(_, conn)| Arc::ptr_eq(&conn, &self.silent_conn))
        }
    }

    /// Three requests ride one silent cached connection, so all three miss at
    /// the same moment. They share ONE fresh dial: three would be the burst
    /// the key-holding seat refuses (gortyn/4.6 review F-25).
    #[tokio::test(start_paused = true)]
    async fn simultaneous_agent_misses_share_one_fresh_dial() {
        let mut rig = SilentAgentRig::new(&random_secret()).await;
        let _replies: Vec<_> = (0..3).map(|_| rig.request(None)).collect();
        let mut missed = Vec::new();
        for _ in 0..3 {
            missed.push(rig.next().await);
        }
        assert_eq!(rig.opened(), 3, "each request tried the cached connection");
        let before = rig.core.tasks.len();
        for event in missed {
            assert!(
                matches!(&event, Event::AgentDial { stale: Some(conn), .. }
                    if Arc::ptr_eq(conn, &rig.silent_conn)),
                "a miss sends the request back, naming the connection"
            );
            rig.core.on_event(event);
        }
        assert_eq!(
            rig.core.tasks.len(),
            before + 1,
            "three misses, one fresh dial"
        );
        assert_eq!(rig.core.agent_dial_flights.by_peer[&rig.id_d].1.len(), 2);
    }

    /// The fresh dial FAILS, with two more misses parked behind it. The silent
    /// connection is still registered, because only a fresh registration
    /// retires it. Each parked request gets one leg of its own, none is handed
    /// the silent connection again, and nothing parks: the n-th caller must
    /// not wait n dial timeouts (the operator's F-25 decision).
    #[tokio::test(start_paused = true)]
    async fn a_failed_agent_flight_sends_no_miss_back_to_the_silent_conn() {
        let mut rig = SilentAgentRig::new(&random_secret()).await;
        let stale = rig.silent_conn.clone();
        let replies: Vec<_> = (0..3).map(|_| rig.request(Some(stale.clone()))).collect();
        assert_eq!(rig.core.agent_dial_flights.by_peer[&rig.id_d].1.len(), 2);
        // The member has no address here, so the flight's dial fails.
        let settled = rig.next().await;
        assert!(matches!(settled, Event::AgentDialSettled { .. }));
        assert!(
            rig.still_registered(),
            "a failed fresh dial leaves the silent connection standing"
        );
        let before = rig.core.tasks.len();
        rig.core.on_event(settled);
        assert_eq!(rig.core.tasks.len(), before + 2, "one leg each");
        assert!(rig.core.agent_dial_flights.by_peer.is_empty());
        for reply in replies {
            let answer = tokio::time::timeout(Duration::from_secs(60), reply)
                .await
                .expect("every request is answered")
                .expect("by a leg, never dropped");
            assert!(
                matches!(&answer, Err(MeshCallError::Unreachable(m)) if m.starts_with("mesh dial")),
                "each dialed by itself, got {:?}",
                answer.map(|_| ())
            );
        }
        assert_eq!(rig.opened(), 0, "none rode the silent connection");
        assert!(rig.rx.try_recv().is_err(), "none came back to park again");
        assert!(rig.still_registered());
    }

    /// An install that takes a relay away while a request waits on the cached
    /// connection: the fresh dial is resolved when the request comes back, so
    /// the relay's hint is stripped, not dialed as it stood before.
    #[tokio::test(start_paused = true)]
    async fn an_agent_miss_is_dialed_at_the_address_of_its_return() {
        let mut rig = SilentAgentRig::new(&random_secret()).await;
        let (tap_tx, mut tap) = mpsc::unbounded_channel();
        rig.core.tap = Some(tap_tx);
        rig.core.static_peers = vec![StaticPeer {
            id: rig.id_d,
            relay_url: Some(SilentAgentRig::RELAY.into()),
            hints: vec![],
        }];
        let _reply = rig.request(None);
        rig.install(2, &[]);
        while tap.try_recv().is_ok() {}
        // Whatever the legs send, until they fall silent.
        while let Ok(Some(event)) =
            tokio::time::timeout(Duration::from_secs(60), rig.rx.recv()).await
        {
            rig.core.on_event(event);
        }
        assert_eq!(
            tap.try_recv().ok(),
            Some(TapEvent::RelayHintStripped {
                peer: rig.id_d,
                url: SilentAgentRig::RELAY.into(),
            }),
            "the fresh dial's address is read under the ceiling in force now"
        );
    }

    /// The seat stops while a request waits on the cached connection. Its
    /// close ends the exchange, which must not start a dial: that would hold
    /// the shutdown's drain for as long as the dial hangs. The leg ends at once
    /// and the dropped reply is what the client reads as `SupervisorStopped`.
    #[tokio::test(start_paused = true)]
    async fn shutdown_during_a_cached_agent_exchange_starts_no_dial() {
        let mut rig = SilentAgentRig::new(&random_secret()).await;
        let reply = rig.request(None);
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(rig.opened(), 1, "the exchange is under way");
        let stopped = tokio::time::Instant::now();
        rig.core.shutdown();
        rig.rx.close();
        rig.far.clear();
        let answer = tokio::time::timeout(Duration::from_secs(60), reply)
            .await
            .expect("the leg ends");
        assert!(
            answer.is_err(),
            "a stopping seat dials nobody, got {:?}",
            answer.map(|answer| answer.map(|_| ()))
        );
        assert_eq!(stopped.elapsed(), Duration::ZERO, "nothing holds the drain");
    }

    /// One return per request. A parked miss is released onto the connection
    /// its flight registered, and that one is silent too: the request is
    /// answered there. A third dial would let a request go round for as long
    /// as fresh connections keep going silent.
    #[tokio::test(start_paused = true)]
    async fn a_second_silent_agent_conn_is_the_requests_answer() {
        let mut rig = SilentAgentRig::new(&random_secret()).await;
        let stale = rig.silent_conn.clone();
        let _leader = rig.request(Some(stale.clone()));
        let parked = rig.request(Some(stale.clone()));
        let (second, _far) = SilentAgentRig::silent_conn(rig.id_d);
        let (registered, selected) = oneshot::channel();
        rig.core.on_event(Event::AgentOutbound {
            conn: rig.core.dialed(Arc::new(second.clone())),
            stale: Some(stale),
            registered,
        });
        assert!(
            selected.await.unwrap().is_some(),
            "the second one registers"
        );
        assert_eq!(
            rig.silent.closes.lock().unwrap().as_slice(),
            &[(CLOSE_SHUTDOWN, b"agent-cache-stale".to_vec())],
            "and only that retires the first"
        );
        let started = tokio::time::Instant::now();
        let answer = tokio::time::timeout(Duration::from_secs(60), parked)
            .await
            .expect("the request ends")
            .expect("with an answer");
        assert!(
            matches!(&answer, Err(MeshCallError::Unreachable(m))
                if m == "a second cached agent connection did not answer"),
            "got {:?}",
            answer.map(|_| ())
        );
        assert_eq!(started.elapsed(), Duration::from_secs(10));
        while let Ok(event) = rig.rx.try_recv() {
            assert!(
                !matches!(event, Event::AgentDial { .. }),
                "a second miss is not sent back"
            );
        }
    }

    /// Both legs that dial after a miss hand the connection it missed on to
    /// the registration, and that is what retires it: the flight's leader, and
    /// a request released by a flight that failed.
    #[tokio::test]
    async fn a_fresh_agent_dial_after_a_miss_replaces_the_silent_conn() {
        for released in [false, true] {
            let target = random_secret();
            let mut rig = SilentAgentRig::new(&target).await;
            let peer = IrohTransport::bind_local(
                target,
                vec![SSH_AGENT_ALPN.to_vec()],
                AdmissionHook::new(rig.core.authorized.clone()),
            )
            .await
            .unwrap()
            .0;
            rig.core.static_peers = vec![StaticPeer {
                id: rig.id_d,
                relay_url: None,
                hints: peer.bound_sockets(),
            }];
            let accepting = tokio::spawn(async move {
                let conn = peer.accept().await.unwrap().into_conn_for_test();
                conn.closed().await
            });
            if released {
                let ahead = (7, Vec::new());
                rig.core.agent_dial_flights.by_peer.insert(rig.id_d, ahead);
            }
            let _reply = rig.request(Some(rig.silent_conn.clone()));
            if released {
                rig.core.on_event(Event::AgentDialSettled {
                    peer: rig.id_d,
                    flight: 7,
                });
            }
            let outbound = rig.next().await;
            assert!(
                matches!(&outbound, Event::AgentOutbound { stale: Some(conn), .. }
                    if Arc::ptr_eq(conn, &rig.silent_conn)),
                "released={released}: the fresh dial names the connection it replaces"
            );
            assert!(rig.still_registered(), "released={released}: not before");
            rig.core.on_event(outbound);
            assert_eq!(
                rig.silent.closes.lock().unwrap().as_slice(),
                &[(CLOSE_SHUTDOWN, b"agent-cache-stale".to_vec())],
                "released={released}"
            );
            accepting.abort();
        }
    }

    /// gortyn/4.6 review F-29: a peer that reconnects while its OLD
    /// connection's streams are still alive — they hold the counter, and
    /// perhaps the TURN — must find that SAME counter. `remove_entry` runs
    /// before the old connection is even closed, so pruning there handed
    /// the new connection a fresh counter: a second turn and a second
    /// stream budget beside the old ones (P4-26's bound, transiently
    /// doubled). The held clone below stands in for a live stream.
    #[tokio::test]
    async fn a_reconnecting_peer_shares_the_counter_its_old_streams_hold() {
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        core.ssh_agent_handler = serve(StubAgent::retaining(&[]));

        let old = StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN);
        core.register_stub(Arc::new(old.clone()), Direction::TheyDialed);
        let old_key = ConnKey {
            peer: id_d,
            id: core.registry[&id_d]
                .iter()
                .find(|c| c.kind == ConnKind::SshAgent)
                .unwrap()
                .id,
        };
        let held = core.agent_slots[&id_d].clone();
        core.terminate(old_key, Input::TransportError("gone".into()), None);
        assert!(
            !core.registry.contains_key(&id_d),
            "the old connection is deregistered"
        );

        core.register_stub(
            Arc::new(StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN)),
            Direction::TheyDialed,
        );
        assert!(
            Arc::ptr_eq(&core.agent_slots[&id_d], &held),
            "the reconnect must join the counter the old streams still hold, \
             never a fresh one with a free turn"
        );
    }

    /// The per-peer stream bound is per PEER: every serving agent connection a
    /// peer registers shares ONE `AgentPeerSlots` — the stream cap and the
    /// requester's TURN (P4-26) — or a peer with four connections would hold
    /// four turns, and four verdicts could be past one install. The
    /// connections here stay registered, so a later registration finding the
    /// peer's counter is the only thing that keeps the SAME one.
    #[tokio::test]
    async fn a_peers_agent_connections_share_one_slot_counter() {
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        core.ssh_agent_handler = serve(StubAgent::retaining(&[]));
        let mut seen = Vec::new();
        for _ in 0..crate::ssh_agent::AGENT_PEER_CONNECTION_LIMIT {
            core.register_stub(
                Arc::new(StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN)),
                Direction::TheyDialed,
            );
            seen.push(
                core.agent_slots
                    .get(&id_d)
                    .expect("a serving agent connection has the peer's counter")
                    .clone(),
            );
        }
        assert_eq!(
            core.registry[&id_d]
                .iter()
                .filter(|c| c.kind == ConnKind::SshAgent)
                .count(),
            crate::ssh_agent::AGENT_PEER_CONNECTION_LIMIT
        );
        assert!(
            seen.iter().all(|slots| Arc::ptr_eq(slots, &seen[0])),
            "every connection of one peer must share its slot counter"
        );
        assert_eq!(
            seen[0].cap(),
            crate::ssh_agent::AGENT_PEER_STREAM_LIMIT,
            "the counter carries the production stream bound"
        );
    }

    /// A served agent connection whose close behaves as noq's does here:
    /// closing it fails every accepted stream's reads FIRST, and only then
    /// its `accept_stream` — the ordering that let a stream's `io` beat the
    /// accept loop's own cancel. `die` is the same death with no close from
    /// this seat (the peer or the transport ended it).
    ///
    /// `linger` holds `close` open after the streams are failed, as a real
    /// close runs on while the woken stream tasks already run on other
    /// workers: on a multi-thread runtime it is the window in which a token
    /// cancelled AFTER the close would be too late.
    struct ClosingConn {
        peer: MeshId,
        incoming: tokio::sync::Mutex<mpsc::UnboundedReceiver<Box<dyn MeshStream>>>,
        streams_dead: CancellationToken,
        accept_dead: CancellationToken,
        closes: std::sync::Mutex<CloseRecord>,
        linger: Duration,
    }

    impl ClosingConn {
        fn die(&self) {
            self.streams_dead.cancel();
            self.accept_dead.cancel();
        }
    }

    #[async_trait::async_trait]
    impl MeshConn for ClosingConn {
        fn peer_id(&self) -> MeshId {
            self.peer
        }
        fn alpn(&self) -> Vec<u8> {
            crate::SSH_AGENT_ALPN.to_vec()
        }
        fn path(&self) -> PathMetrics {
            PathMetrics::default()
        }
        fn rx_datagrams(&self) -> u64 {
            0
        }
        async fn open_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            Err(MeshError::Stream("stub".into()))
        }
        async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            let mut incoming = self.incoming.lock().await;
            tokio::select! {
                () = self.accept_dead.cancelled() => Err(MeshError::Stream("closed".into())),
                next = incoming.recv() => next.ok_or_else(|| MeshError::Stream("closed".into())),
            }
        }
        fn close(&self, code: u32, reason: &[u8]) {
            self.closes.lock().unwrap().push((code, reason.to_vec()));
            self.streams_dead.cancel();
            std::thread::sleep(self.linger);
            self.accept_dead.cancel();
        }
        async fn closed(&self) -> CloseCause {
            std::future::pending().await
        }
    }

    /// One accepted stream of a [`ClosingConn`]: a duplex whose reads and
    /// writes fail with an I/O error once the connection is dead.
    struct DyingStream {
        inner: tokio::io::DuplexStream,
        dead: CancellationToken,
        dead_wait: std::pin::Pin<Box<tokio_util::sync::WaitForCancellationFutureOwned>>,
        /// Bytes the serve task has read — how a test knows a frame was
        /// CONSUMED rather than merely sent.
        read: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl DyingStream {
        fn poll_dead(&mut self, cx: &mut std::task::Context<'_>) -> bool {
            self.dead.is_cancelled() || self.dead_wait.as_mut().poll(cx).is_ready()
        }
    }

    fn connection_lost() -> std::io::Error {
        std::io::Error::new(std::io::ErrorKind::ConnectionAborted, "connection lost")
    }

    impl tokio::io::AsyncRead for DyingStream {
        fn poll_read(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
            buf: &mut tokio::io::ReadBuf<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            if self.poll_dead(cx) {
                return std::task::Poll::Ready(Err(connection_lost()));
            }
            let before = buf.filled().len();
            let polled = std::pin::Pin::new(&mut self.inner).poll_read(cx, buf);
            self.read.fetch_add(
                buf.filled().len() - before,
                std::sync::atomic::Ordering::SeqCst,
            );
            polled
        }
    }

    impl tokio::io::AsyncWrite for DyingStream {
        fn poll_write(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
            buf: &[u8],
        ) -> std::task::Poll<std::io::Result<usize>> {
            if self.poll_dead(cx) {
                return std::task::Poll::Ready(Err(connection_lost()));
            }
            std::pin::Pin::new(&mut self.inner).poll_write(cx, buf)
        }
        fn poll_flush(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::pin::Pin::new(&mut self.inner).poll_flush(cx)
        }
        fn poll_shutdown(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::pin::Pin::new(&mut self.inner).poll_shutdown(cx)
        }
    }

    impl MeshStream for DyingStream {
        fn reset(&mut self) {}
    }

    /// Accepts every open; a request never completes (the upstream is a
    /// human who has not answered), so one stream holds the peer's turn and
    /// the next queues behind it. Records every `ended`.
    struct HeldAgent {
        retains: std::sync::atomic::AtomicBool,
        requests: Arc<std::sync::atomic::AtomicUsize>,
        ended: Arc<std::sync::Mutex<Vec<(crate::ssh_agent::AgentStreamEnd, u64)>>>,
    }

    struct HeldSession {
        requests: Arc<std::sync::atomic::AtomicUsize>,
        ended: Arc<std::sync::Mutex<Vec<(crate::ssh_agent::AgentStreamEnd, u64)>>>,
    }

    #[async_trait::async_trait]
    impl crate::ssh_agent::SshAgentHandler for HeldAgent {
        async fn open(
            &self,
            _peer: MeshId,
            _set: AuthorizedSet,
            _open: crate::ssh_agent::AgentOpen,
        ) -> crate::ssh_agent::AgentOpenVerdict {
            crate::ssh_agent::AgentOpenVerdict::Accepted(Box::new(HeldSession {
                requests: self.requests.clone(),
                ended: self.ended.clone(),
            }))
        }
        fn retains_key(
            &self,
            _peer: MeshId,
            _set: &AuthorizedSet,
            _key_fp: &str,
            _now: u64,
        ) -> bool {
            self.retains.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    #[async_trait::async_trait]
    impl crate::ssh_agent::AgentSession for HeldSession {
        async fn request(
            &mut self,
            _peer: MeshId,
            _set: AuthorizedSet,
            _message: zeroize::Zeroizing<Vec<u8>>,
            _keys: &dyn crate::ssh_agent::AgentKeySink,
        ) -> crate::ssh_agent::AgentOutcome {
            self.requests
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            std::future::pending().await
        }
        async fn ended(self: Box<Self>, end: crate::ssh_agent::AgentStreamEnd, requests: u64) {
            self.ended.lock().unwrap().push((end, requests));
        }
    }

    #[derive(Clone, Copy, Debug)]
    enum AgentConnEnd {
        /// The key-coverage sweep closes it (`grant-revoked`).
        Sweep,
        /// Daemon shutdown closes it.
        Shutdown,
        /// The peer or the transport ends it; this seat issues no close. The
        /// watcher's report reaches the core FIRST, so a token cancelled on
        /// any removal would be seen before the reads fail.
        PeerGone,
        /// The keepalive declares it dead: the seat closes a connection the
        /// transport already lost.
        KeepaliveTimeout,
    }

    /// Serve an agent connection carrying an IDLE stream, a PENDING one (its
    /// request holds the peer's turn) and a QUEUED one (its request waits
    /// for that turn), end the connection the way `how` says, and return the
    /// three close rows the session saw.
    async fn agent_close_rows(
        how: AgentConnEnd,
        linger: Duration,
    ) -> Vec<(crate::ssh_agent::AgentStreamEnd, u64)> {
        use crate::ssh_agent::{
            AgentDecision, AgentFrame, AgentOpenFrame, AgentRequest, AgentWire, agent_decision,
            agent_frame,
        };
        const KEY: &str = "SHA256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let ended = Arc::new(std::sync::Mutex::new(Vec::new()));
        let agent = Arc::new(HeldAgent {
            retains: std::sync::atomic::AtomicBool::new(true),
            requests: requests.clone(),
            ended: ended.clone(),
        });
        core.ssh_agent_handler = serve(agent.clone());

        let (incoming_tx, incoming_rx) = mpsc::unbounded_channel();
        let conn = Arc::new(ClosingConn {
            peer: id_d,
            incoming: tokio::sync::Mutex::new(incoming_rx),
            streams_dead: CancellationToken::new(),
            accept_dead: CancellationToken::new(),
            closes: std::sync::Mutex::new(Vec::new()),
            linger,
        });
        core.register_stub(conn.clone(), Direction::TheyDialed);
        let key = ConnKey {
            peer: id_d,
            id: core.registry[&id_d]
                .iter()
                .find(|c| c.kind == ConnKind::SshAgent)
                .expect("the agent connection is registered and served")
                .id,
        };
        assert_eq!(core.record_served_key(key, KEY.to_string()), Ok(()));

        let mut clients = Vec::new();
        let mut consumed = Vec::new();
        let mut open_len = 0;
        for i in 0..3u8 {
            let (client, server) = tokio::io::duplex(1 << 16);
            let dead = conn.streams_dead.clone();
            let read = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            incoming_tx
                .send(Box::new(DyingStream {
                    inner: server,
                    dead_wait: Box::pin(dead.clone().cancelled_owned()),
                    dead,
                    read: read.clone(),
                }) as Box<dyn MeshStream>)
                .unwrap();
            consumed.push(read);
            let mut wire = AgentWire::new(Box::new(proxenos_ipc::PlainMeshStream::new(client)));
            let open = AgentOpenFrame {
                correlation_id: format!("3f2504e0-4f89-41d3-9a0c-0305e82c33{i:02x}"),
                principal: None,
            };
            open_len = 4 + open.encoded_len();
            wire.write_frame(&open).await.unwrap();
            let decision: AgentDecision = wire
                .read_frame(crate::ssh_agent::AGENT_MAX_FRAME_LEN)
                .await
                .unwrap();
            assert!(
                matches!(decision.body, Some(agent_decision::Body::Accepted(_))),
                "stream {i} was not accepted: {decision:?}"
            );
            clients.push(wire);
        }
        // Stream 1 takes the turn and holds it; stream 2 queues behind it;
        // stream 0 stays idle.
        let request = AgentFrame {
            body: Some(agent_frame::Body::Request(AgentRequest {
                message: vec![11],
            })),
        };
        clients[1].write_frame(&request).await.unwrap();
        let patience = tokio::time::Instant::now() + Duration::from_secs(5);
        while requests.load(std::sync::atomic::Ordering::SeqCst) == 0 {
            assert!(
                tokio::time::Instant::now() < patience,
                "stream 1's request never reached the handler"
            );
            tokio::task::yield_now().await;
        }
        clients[2].write_frame(&request).await.unwrap();
        // QUEUED, observably: the serve task has consumed stream 2's whole
        // request. From there it counts the request and waits for the turn
        // without yielding, so however the close lands the row carries it.
        let queued = open_len + 4 + request.encoded_len();
        let patience = tokio::time::Instant::now() + Duration::from_secs(5);
        while consumed[2].load(std::sync::atomic::Ordering::SeqCst) < queued {
            assert!(
                tokio::time::Instant::now() < patience,
                "stream 2's request was never read"
            );
            tokio::task::yield_now().await;
        }
        assert_eq!(
            requests.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "stream 2 must be QUEUED behind stream 1's turn, not in the handler"
        );

        match how {
            AgentConnEnd::Sweep => {
                agent
                    .retains
                    .store(false, std::sync::atomic::Ordering::SeqCst);
                core.sweep(now_unix());
                assert_eq!(
                    conn.closes.lock().unwrap().clone(),
                    vec![(CLOSE_REVOKED, b"grant-revoked".to_vec())]
                );
            }
            AgentConnEnd::Shutdown => {
                core.shutdown();
                assert_eq!(
                    conn.closes.lock().unwrap().clone(),
                    vec![(CLOSE_SHUTDOWN, b"shutdown".to_vec())]
                );
            }
            AgentConnEnd::PeerGone => {
                core.terminate(key, Input::TransportError("lost".into()), None);
                assert!(conn.closes.lock().unwrap().is_empty());
                conn.die();
            }
            AgentConnEnd::KeepaliveTimeout => {
                for _ in 0..inert_keepalive().gone_misses {
                    core.on_event(Event::MissedPing { key });
                }
                assert_eq!(
                    conn.closes.lock().unwrap().clone(),
                    vec![(
                        crate::CLOSE_KEEPALIVE_TIMEOUT,
                        b"keepalive-timeout".to_vec()
                    )]
                );
            }
        }
        let patience = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            let rows = ended.lock().unwrap().clone();
            if rows.len() == 3 {
                let mut rows = rows;
                rows.sort_by_key(|(_, requests)| *requests);
                drop(clients);
                return rows;
            }
            assert!(
                tokio::time::Instant::now() < patience,
                "close rows after {how:?}: {rows:?}"
            );
            tokio::task::yield_now().await;
        }
    }

    /// The seat's own close is `mesh_closed` on EVERY accepted stream,
    /// whatever state it was in and whichever `select!` arm noticed first;
    /// a connection the peer or the transport ended is `io` on every one
    /// (the PRD's terminal table, both rows). The supervisor cancels the
    /// connection's token BEFORE it closes, and the tenant attributes at one
    /// site — so the order the fake wakes things in (reads before accept,
    /// noq's) cannot decide the row.
    #[tokio::test]
    async fn the_seats_own_close_is_mesh_closed_on_every_stream_and_a_dead_connection_is_io() {
        use crate::ssh_agent::AgentStreamEnd::{Io, MeshClosed};
        for how in [AgentConnEnd::Sweep, AgentConnEnd::Shutdown] {
            assert_eq!(
                agent_close_rows(how, Duration::ZERO).await,
                vec![(MeshClosed, 0), (MeshClosed, 1), (MeshClosed, 1)],
                "{how:?}"
            );
        }
        for how in [AgentConnEnd::PeerGone, AgentConnEnd::KeepaliveTimeout] {
            assert_eq!(
                agent_close_rows(how, Duration::ZERO).await,
                vec![(Io, 0), (Io, 1), (Io, 1)],
                "{how:?}"
            );
        }
    }

    /// The same, where the stream tasks and the supervisor really race.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn the_seats_own_close_is_mesh_closed_under_a_multi_thread_runtime() {
        use crate::ssh_agent::AgentStreamEnd::MeshClosed;
        for round in 0..16 {
            let how = if round % 2 == 0 {
                AgentConnEnd::Sweep
            } else {
                AgentConnEnd::Shutdown
            };
            assert_eq!(
                agent_close_rows(how, Duration::from_millis(50)).await,
                vec![(MeshClosed, 0), (MeshClosed, 1), (MeshClosed, 1)],
                "round {round}, {how:?}"
            );
        }
    }

    /// gortyn/4.1 P4-10: the agent key-coverage sweep clause kills a
    /// coverage-lost agent connection and SPARES every other kind on the
    /// SAME peer.
    ///
    /// **The complementary assertion is the discriminating one** (the ssh
    /// clause's lesson, verbatim): every "the agent conn dies" assertion
    /// passes whether the clause is scoped or registry-wide. What catches an
    /// unscoped clause is that the peer's live presence, stoa, coord,
    /// inference and SSH connections — including an ssh conn with a valid
    /// admission of its own — are still REGISTERED after the sweep.
    ///
    /// Membership, the relay ceiling and the ssh admission all stay valid
    /// here, so coverage loss is the only thing that can have killed
    /// anything.
    #[tokio::test]
    async fn the_agent_sweep_kills_a_coverage_lost_agent_conn_and_spares_every_other_kind() {
        const KEY: &str = "SHA256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        let agent = StubAgent::retaining(&[KEY]);
        core.ssh_agent_handler = serve(agent.clone());
        core.ssh_handler = serve(Arc::new(StubSsh {
            admit: false,
            retain: true,
        }));
        core.stoa_handler = serve(StubHandler::new());
        core.inference_handler = serve(Arc::new(StubInference));
        core.coord = Some(Arc::new(CoordServerState::new(
            root.root_public_sec1(),
            core.authorized.clone(),
            core.installed.clone(),
        )));

        // The agent connection under test, with one served key recorded
        // through the production event (never by reaching into the entry).
        let target = StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN);
        core.register_stub(Arc::new(target.clone()), Direction::TheyDialed);
        let agent_key = ConnKey {
            peer: id_d,
            id: core.registry[&id_d]
                .iter()
                .find(|c| c.kind == ConnKind::SshAgent)
                .unwrap()
                .id,
        };
        assert_eq!(
            core.record_served_key(agent_key, KEY.to_string()),
            Ok(()),
            "a covered key records and survives the record-time re-check"
        );

        // Every other kind on the SAME peer — the complementary control.
        // The ssh conn carries a VALID admission of its own, so an unscoped
        // agent clause would have to spare it on coverage grounds alone.
        let mut others = Vec::new();
        for alpn in [
            PRESENCE_ALPN,
            STOA_ALPN,
            INFERENCE_ALPN,
            COORD_ALPN,
            SSH_ALPN,
        ] {
            let conn = StubConn::with_alpn(id_d, alpn);
            core.register_stub(Arc::new(conn.clone()), Direction::TheyDialed);
            others.push((alpn, conn));
        }
        let ssh_key = ConnKey {
            peer: id_d,
            id: core.registry[&id_d]
                .iter()
                .find(|c| c.kind == ConnKind::Ssh)
                .unwrap()
                .id,
        };
        core.on_event(Event::SshAdmitted {
            key: ssh_key,
            target_service: "ssh".into(),
        });
        assert!(
            core.registry[&id_d]
                .iter()
                .any(|c| c.kind == ConnKind::Ssh && !c.admitted_services.is_empty()),
            "the ssh control must actually hold an admission"
        );

        // Revoke coverage for the agent key and sweep.
        agent.revoke(KEY);
        core.sweep(now_unix());

        assert_eq!(
            target.closes(),
            vec![(CLOSE_REVOKED, b"grant-revoked".to_vec())],
            "a coverage-lost agent connection closes CLOSE_REVOKED/grant-revoked"
        );
        // THE discriminating assertions.
        for (alpn, conn) in &others {
            assert!(
                conn.closes().is_empty(),
                "the agent clause must spare {}: {:?}",
                String::from_utf8_lossy(alpn),
                conn.closes()
            );
        }
        let kinds: Vec<ConnKind> = core.registry[&id_d].iter().map(|c| c.kind).collect();
        assert!(
            !kinds.contains(&ConnKind::SshAgent),
            "the agent entry is deregistered"
        );
        for kind in [
            ConnKind::Presence,
            ConnKind::Stoa,
            ConnKind::Inference,
            ConnKind::Coord,
            ConnKind::Ssh,
        ] {
            assert!(
                kinds.contains(&kind),
                "{kind:?} on the same peer is still REGISTERED after the sweep"
            );
        }
        // The peer's slot counter is pruned with its last agent connection —
        // once its serve task no longer holds it (F-29). A stub connection's
        // accept never fails, so its serve task is ended here by hand; in
        // production the close fails the accept and the task drains.
        assert!(
            core.agent_slots.contains_key(&id_d),
            "a counter a serve task still holds survives its connection's removal"
        );
        core.tasks.abort_all();
        while core.tasks.join_next().await.is_some() {}
        core.sweep(now_unix());
        assert!(
            !core.agent_slots.contains_key(&id_d),
            "the slot counter is dropped once its last holder has ended"
        );
    }

    /// future/0120: the membership sweep judges at the clock. D's cert lapsed
    /// a minute ago while the installed set (built an hour ago, the cert then
    /// in window) still carries it: the sweep closes D's live connection as a
    /// revocation and drops its entry, with no new install. E (in window) is
    /// untouched.
    #[tokio::test]
    async fn the_sweep_closes_a_member_whose_cert_lapsed_since_the_install() {
        let sk = random_secret();
        let (id_self, id_d, id_e) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
            (id_e, "00000000-0000-4000-8000-0000000000ee"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        let (d, e) = (
            StubConn::with_alpn(id_d, PRESENCE_ALPN),
            StubConn::with_alpn(id_e, PRESENCE_ALPN),
        );
        core.register_stub(Arc::new(d.clone()), Direction::WeDialed);
        core.register_stub(Arc::new(e.clone()), Direction::WeDialed);

        let now = now_unix();
        let certs: Vec<_> = members
            .iter()
            .map(|(id, dev)| {
                let mut payload = member_payload(*id, dev);
                if *id == id_d {
                    payload.not_after_unix = now - 60;
                }
                root.mint(payload).unwrap()
            })
            .collect();
        let lapsed = AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &certs, &[]).unwrap(),
            &root.root_public_sec1(),
            now - 3600,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        assert!(lapsed.contains(&id_d), "the rig: D is still IN the set");
        *authorized.write().unwrap() = lapsed;

        core.sweep(now_unix());

        assert_eq!(
            d.closes(),
            vec![(CLOSE_REVOKED, b"revoked".to_vec())],
            "a lapsed member's live connection closes as a revocation"
        );
        assert!(e.closes().is_empty(), "an in-window member is untouched");
        assert!(!core.registry.contains_key(&id_d), "D's entry is gone");
        assert!(core.registry.contains_key(&id_e));
    }

    /// The tick's sweep judges at the tick's own instant (`on_tick`'s `now`),
    /// never at a second read of the wall clock: D's cert is in window by the
    /// real clock and lapsed at the instant the tick is given, so only a
    /// sweep that takes the tick's `now` closes D on this tick.
    #[tokio::test]
    async fn the_tick_sweeps_at_its_own_instant_not_a_second_clock_read() {
        let sk = random_secret();
        let (id_self, id_d, id_e) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
            (id_e, "00000000-0000-4000-8000-0000000000ee"),
        ];
        let now = now_unix();
        let certs: Vec<_> = members
            .iter()
            .map(|(id, dev)| {
                let mut payload = member_payload(*id, dev);
                if *id == id_d {
                    payload.not_after_unix = now + 3600;
                }
                root.mint(payload).unwrap()
            })
            .collect();
        let snap = root.sign_snapshot(1, &certs, &[]).unwrap().encode_to_vec();
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap, SnapshotSource::File, now)
                .installed()
        );
        let (d, e) = (
            StubConn::with_alpn(id_d, PRESENCE_ALPN),
            StubConn::with_alpn(id_e, PRESENCE_ALPN),
        );
        core.register_stub(Arc::new(d.clone()), Direction::WeDialed);
        core.register_stub(Arc::new(e.clone()), Direction::WeDialed);

        core.on_tick(None, now + 3600);
        assert!(
            d.closes().is_empty(),
            "the expiry instant itself is in window"
        );

        core.on_tick(None, now + 3601);
        assert_eq!(
            d.closes(),
            vec![(CLOSE_REVOKED, b"revoked".to_vec())],
            "the tick's own instant decides: D lapsed at it, so D closes on this tick"
        );
        assert!(e.closes().is_empty(), "an in-window member is untouched");
    }

    /// The lapse report's decision (`future/0120`, the loud half), row by row:
    /// who has lapsed at an instant, and whether every OTHER member has.
    #[test]
    fn lapsed_members_names_each_lapse_and_the_whole_fleet_lapse() {
        let root = MeshRoot::generate();
        let (me, a, b) = ([1u8; 32], [2u8; 32], [3u8; 32]);
        let now = now_unix();
        let cert = |id: [u8; 32], dev: &str, not_after: u64| {
            let mut p = member_payload(id, dev);
            p.not_after_unix = not_after;
            root.mint(p).unwrap()
        };
        let certs = vec![
            cert(me, "00000000-0000-4000-8000-0000000000a0", now + 1000),
            cert(a, "00000000-0000-4000-8000-0000000000a1", now + 100),
            cert(b, "00000000-0000-4000-8000-0000000000a2", now + 200),
        ];
        let set = AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &certs, &[]).unwrap(),
            &root.root_public_sec1(),
            now,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        let ids = |v: &[Lapse]| v.iter().map(|r| r.0).collect::<Vec<_>>();

        let (l, all, own) = lapsed_members(&set, me, now + 100);
        assert!(
            l.is_empty() && !all && !own,
            "the instant itself is in window"
        );
        let (l, all, own) = lapsed_members(&set, me, now + 101);
        assert_eq!((ids(&l), all, own), (vec![a], false, false), "one lapse");
        assert_eq!(
            l[0].1.as_deref(),
            Some("00000000-0000-4000-8000-0000000000a1")
        );
        assert_eq!(l[0].2, Some(now + 100));
        let (l, all, own) = lapsed_members(&set, me, now + 201);
        assert_eq!(
            (ids(&l), all, own),
            (vec![a, b], true, false),
            "every other member"
        );
        let (l, all, own) = lapsed_members(&set, me, now + 1001);
        assert_eq!(
            (ids(&l), all, own),
            (vec![me, a, b], true, true),
            "this seat's own too"
        );
        let alone = AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &certs[..1], &[]).unwrap(),
            &root.root_public_sec1(),
            now,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        assert!(
            !lapsed_members(&alone, me, now).1,
            "no other member: never the fleet error"
        );
        let (_, all, own) = lapsed_members(&alone, me, now + 1001);
        assert!(
            own && !all,
            "a lone seat's own lapse: the own error, never the fleet error"
        );
        // The fleet error names how the remedy reaches the seat: the mesh
        // cannot carry it, so the snapshot file, on every seat.
        for words in ["over the mesh", "snapshot file", "each seat"] {
            assert!(
                EVERY_OTHER_MEMBER_LAPSED.contains(words),
                "the fleet error says {words:?}: {EVERY_OTHER_MEMBER_LAPSED}"
            );
        }
        // The own error names the same remedy, for this seat.
        for words in ["this seat", "over the mesh", "snapshot file"] {
            assert!(
                OWN_CERT_LAPSED.contains(words),
                "the own error says {words:?}: {OWN_CERT_LAPSED}"
            );
        }
    }

    /// A lapse is reported once per lapse, not once per epoch: a member back
    /// in window (a clock stepped backwards, which `contains_at` re-admits) is
    /// forgotten, so its second lapse in the same epoch reports again, and so
    /// do the whole-fleet ERROR and this seat's own-lapse ERROR.
    #[tokio::test]
    async fn a_second_lapse_in_one_epoch_is_reported_again() {
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let now = now_unix();
        let mut own = member_payload(id_self, "00000000-0000-4000-8000-00000000d5e1");
        own.not_after_unix = now + 1000;
        let mut other = member_payload(id_d, "00000000-0000-4000-8000-0000000000dd");
        other.not_after_unix = now + 100;
        let certs = vec![root.mint(own).unwrap(), root.mint(other).unwrap()];
        let snap = root.sign_snapshot(1, &certs, &[]).unwrap().encode_to_vec();
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap, SnapshotSource::File, now)
                .installed()
        );
        let reported = |core: &SupervisorCore| {
            (
                core.lapse_reported.members.contains(&id_d),
                core.lapse_reported.every_other,
            )
        };

        core.report_lapsed_members(now + 101);
        assert_eq!(reported(&core), (true, true), "the first lapse is reported");
        core.report_lapsed_members(now + 50);
        assert_eq!(
            reported(&core),
            (false, false),
            "back in window (the clock stepped back): forgotten"
        );
        core.report_lapsed_members(now + 101);
        assert_eq!(
            reported(&core),
            (true, true),
            "the second lapse in the same epoch is reported again"
        );

        // This seat's own cert (it lapses at `now + 1000`), the same way.
        core.report_lapsed_members(now + 1001);
        assert!(core.lapse_reported.own, "the seat's own lapse is reported");
        core.report_lapsed_members(now + 900);
        assert!(
            !core.lapse_reported.own,
            "the seat's own cert back in window: forgotten"
        );
        core.report_lapsed_members(now + 1001);
        assert!(
            core.lapse_reported.own,
            "the seat's own second lapse is reported again"
        );
    }

    /// gortyn/4.6 review F-15: a requester whose cert has LAPSED, while the
    /// installed set still carries it, has its agent connection closed as
    /// MEMBERSHIP loss (`revoked`), never as grant omission (`grant-revoked`).
    /// Threat-model rulings 2 and 3.
    ///
    /// Since `future/0120` the membership clause judges at the clock, so it
    /// is that clause, not the agent clause, that closes D here; both say
    /// `revoked`. The agent clause's own lapse attribution, at its
    /// boundaries and at the one instant its handler is given, is pinned by
    /// `the_lapse_attribution_holds_at_its_boundaries_and_at_the_handlers_instant`.
    /// The control is a second, in-window requester whose key lost coverage
    /// in the same sweep: it keeps `grant-revoked`.
    #[tokio::test]
    async fn a_lapsed_requesters_agent_conn_closes_revoked_not_grant_revoked() {
        const KEY_D: &str = "SHA256:ddddddddddddddddddddddddddddddddddddddddddd";
        const KEY_E: &str = "SHA256:eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
        let sk = random_secret();
        let (id_self, id_d, id_e) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
            (id_e, "00000000-0000-4000-8000-0000000000ee"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        let agent = StubAgent::retaining(&[KEY_D, KEY_E]);
        core.ssh_agent_handler = serve(agent.clone());

        let mut conns = Vec::new();
        for (peer, served) in [(id_d, KEY_D), (id_e, KEY_E)] {
            let conn = StubConn::with_alpn(peer, crate::SSH_AGENT_ALPN);
            core.register_stub(Arc::new(conn.clone()), Direction::TheyDialed);
            let key = ConnKey {
                peer,
                id: core.registry[&peer]
                    .iter()
                    .find(|c| c.kind == ConnKind::SshAgent)
                    .unwrap()
                    .id,
            };
            assert_eq!(core.record_served_key(key, served.to_string()), Ok(()));
            conns.push(conn);
        }

        // The same members, but D's cert lapsed a minute ago. The set is
        // built as of an hour ago, when that cert was in its window — the
        // shape of a set installed before the lapse and not yet replaced.
        let now = now_unix();
        let certs: Vec<_> = members
            .iter()
            .map(|(id, dev)| {
                let mut payload = member_payload(*id, dev);
                if *id == id_d {
                    payload.not_after_unix = now - 60;
                }
                root.mint(payload).unwrap()
            })
            .collect();
        let lapsed = AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &certs, &[]).unwrap(),
            &root.root_public_sec1(),
            now - 3600,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        assert!(
            lapsed.contains(&id_d),
            "the rig: the lapsed requester is still IN the installed set"
        );
        *authorized.write().unwrap() = lapsed;

        // What the real handler answers for both: D resolves to nothing (a
        // lapsed cert), E's key lost its grant.
        agent.revoke(KEY_D);
        agent.revoke(KEY_E);
        core.sweep(now_unix());

        assert_eq!(
            conns[0].closes(),
            vec![(CLOSE_REVOKED, b"revoked".to_vec())],
            "a lapsed requester's agent connection closes as membership loss"
        );
        assert_eq!(
            conns[1].closes(),
            vec![(CLOSE_REVOKED, b"grant-revoked".to_vec())],
            "an in-window requester's coverage loss stays grant-revoked"
        );
    }

    /// gortyn/4.6 review F-15, round 2: `agent_coverage_close`'s attribution
    /// at its boundaries. The cert lapses at `not_after` exclusive (a
    /// cert is in window AT its `not_after`, as `verify_cert` reads it); an
    /// unbound peer is never "lapsed"; this seat's own loss, judged from the
    /// given set at the given instant, labels `revoked` whatever the peer's
    /// term says; and the handler judges at the SAME instant the label reads,
    /// so no expiry second can fall between its answer and the label (it
    /// reads no clock of its own).
    #[tokio::test]
    async fn the_lapse_attribution_holds_at_its_boundaries_and_at_the_handlers_instant() {
        use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
        /// Retains nothing, and records the instant it was asked to judge at.
        struct Losing {
            judged_at: AtomicU64,
        }
        #[async_trait::async_trait]
        impl crate::ssh_agent::SshAgentHandler for Losing {
            async fn open(
                &self,
                _peer: MeshId,
                _set: AuthorizedSet,
                _open: crate::ssh_agent::AgentOpen,
            ) -> crate::ssh_agent::AgentOpenVerdict {
                crate::ssh_agent::AgentOpenVerdict::Refused {
                    reason: "stub".into(),
                }
            }
            fn retains_key(
                &self,
                _peer: MeshId,
                _set: &AuthorizedSet,
                _key_fp: &str,
                now: u64,
            ) -> bool {
                self.judged_at.store(now, SeqCst);
                false
            }
        }

        const KEY: &str = "SHA256:ddddddddddddddddddddddddddddddddddddddddddd";
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        core.ssh_agent_handler = serve(StubAgent::retaining(&[KEY]));
        core.register_stub(
            Arc::new(StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN)),
            Direction::TheyDialed,
        );
        let key = ConnKey {
            peer: id_d,
            id: core.registry[&id_d][0].id,
        };
        assert_eq!(core.record_served_key(key, KEY.to_string()), Ok(()));
        let conn = &core.registry[&id_d][0];

        // D's cert has `not_after` = X; the set was built while it was in
        // window.
        let x = now_unix() - 60;
        let certs: Vec<_> = members
            .iter()
            .map(|(id, dev)| {
                let mut payload = member_payload(*id, dev);
                if *id == id_d {
                    payload.not_after_unix = x;
                }
                root.mint(payload).unwrap()
            })
            .collect();
        let set = AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &certs, &[]).unwrap(),
            &root.root_public_sec1(),
            x - 3600,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        assert_eq!(
            set.not_after_of("00000000-0000-4000-8000-0000000000dd"),
            Some(x)
        );

        // (row, the set, the instant, the expected close). In every set but
        // the last this seat is in window at every instant its rows judge, so
        // those rows judge the PEER's term alone; the "unbound" set binds this
        // seat and not D. The last set lapses THIS seat at `x - 1` and keeps D
        // in window, so only this seat's own term can make its row `revoked`.
        let unbound = AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &certs[..1], &[]).unwrap(),
            &root.root_public_sec1(),
            x - 3600,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        assert!(unbound.contains(&id_self) && unbound.sole_device_uuid_of(&id_d).is_none());
        let own_certs: Vec<_> = members
            .iter()
            .map(|(id, dev)| {
                let mut payload = member_payload(*id, dev);
                if *id == id_self {
                    payload.not_after_unix = x - 1;
                }
                root.mint(payload).unwrap()
            })
            .collect();
        let own_lapsed = AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &own_certs, &[]).unwrap(),
            &root.root_public_sec1(),
            x - 3600,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        assert!(!own_lapsed.contains_at(&id_self, x) && own_lapsed.contains_at(&id_d, x));
        assert!(set.contains_at(&id_self, x + 1) && unbound.contains_at(&id_self, x + 1));
        let rows: [(&str, &AuthorizedSet, u64, Input); 4] = [
            (
                "AT not_after: still in window",
                &set,
                x,
                Input::GrantRevoked,
            ),
            ("one second past", &set, x + 1, Input::Revoked),
            (
                "an unbound peer is never lapsed",
                &unbound,
                x + 1,
                Input::GrantRevoked,
            ),
            (
                "this seat's own loss, the peer in window",
                &own_lapsed,
                x,
                Input::Revoked,
            ),
        ];
        for (row, set, now, expected) in rows {
            let handler = Arc::new(Losing {
                judged_at: AtomicU64::new(0),
            });
            let served = Served::new(handler.clone() as Arc<dyn crate::ssh_agent::SshAgentHandler>);
            let got = agent_coverage_close(&served, id_d, conn, set, now, id_self);
            assert_eq!(got, Some(expected), "{row}");
            assert_eq!(
                handler.judged_at.load(SeqCst),
                now,
                "{row}: the handler judges at the label's instant"
            );
        }
    }

    /// `future/0120`: a seat that is not a member at its own clock (its cert
    /// lapsed, or a newer set no longer binds it) fails its seat proof, so its
    /// handlers retain nothing for any peer. The grant and agent clauses then
    /// close the served connections they judge (an ssh connection holding an
    /// admission, an agent connection holding a recorded key) `revoked`, a
    /// membership loss on this side, never `grant-revoked`, which is grant
    /// omission's. Only the label is this seat's membership; whether a
    /// connection closes stays the handler's answer (at posture `audit` the
    /// real ssh handler retains everything, so no ssh connection closes).
    /// Served connections of other kinds, and ones with nothing admitted or
    /// recorded, are not closed by this seat. The handlers here are scripted
    /// per peer: each row withdraws exactly the peer it judges.
    ///
    /// Rows: (1) nothing lost; (2) a peer's coverage withdrawn while this seat
    /// is a member in window keeps `grant-revoked` on both clauses; (3) this
    /// seat's cert lapsed; (4) the record-time re-check at that lapse, the
    /// sweep's other caller; (5) this seat removed from the set.
    #[tokio::test]
    async fn a_seat_that_is_not_a_member_closes_its_covered_conns_revoked() {
        /// Retains every admitted service except a scripted peer's.
        struct PeerSsh {
            losing: std::sync::Mutex<HashSet<MeshId>>,
        }
        #[async_trait::async_trait]
        impl crate::ssh::SshHandler for PeerSsh {
            async fn admit(
                &self,
                _peer: MeshId,
                _set: AuthorizedSet,
                _open: crate::ssh::SshOpen,
            ) -> crate::ssh::SshAdmission {
                crate::ssh::SshAdmission::Refused {
                    reason: "stub".into(),
                }
            }
            fn retains(
                &self,
                peer: MeshId,
                _set: &AuthorizedSet,
                _target_service: &str,
                _now: u64,
            ) -> bool {
                !self.losing.lock().unwrap().contains(&peer)
            }
            async fn destination_confirmed(&self, _: MeshId, _: SocketAddr, _: SocketAddr) -> bool {
                true
            }
            fn stream_closed(&self, _peer: MeshId, _info: crate::ssh::SshStreamClosed) {}
        }

        const KEY_D: &str = "SHA256:ddddddddddddddddddddddddddddddddddddddddddd";
        const KEY_E: &str = "SHA256:eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
        const KEY_F: &str = "SHA256:fffffffffffffffffffffffffffffffffffffffffff";
        let sk = random_secret();
        let (id_self, id_d, id_e, id_f) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
            *random_secret().public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
            (id_e, "00000000-0000-4000-8000-0000000000ee"),
            (id_f, "00000000-0000-4000-8000-0000000000ff"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        let ssh = Arc::new(PeerSsh {
            losing: std::sync::Mutex::new(HashSet::new()),
        });
        core.ssh_handler = serve(ssh.clone());
        let agent = StubAgent::retaining(&[KEY_D, KEY_E, KEY_F]);
        core.ssh_agent_handler = serve(agent.clone());

        // A served agent connection for `peer`, registered through the
        // production path; returns its stub and key.
        let register_agent = |core: &mut SupervisorCore, peer: MeshId| {
            let conn = StubConn::with_alpn(peer, crate::SSH_AGENT_ALPN);
            core.register_stub(Arc::new(conn.clone()), Direction::TheyDialed);
            let key = ConnKey {
                peer,
                id: core.registry[&peer]
                    .iter()
                    .find(|c| c.kind == ConnKind::SshAgent)
                    .unwrap()
                    .id,
            };
            (conn, key)
        };
        // Per peer: a served ssh connection holding an admission, and a
        // served agent connection holding a recorded key, both through the
        // production events.
        let mut conns = HashMap::new();
        for (peer, served) in [(id_d, KEY_D), (id_e, KEY_E), (id_f, KEY_F)] {
            let ssh_conn = StubConn::with_alpn(peer, SSH_ALPN);
            core.register_stub(Arc::new(ssh_conn.clone()), Direction::TheyDialed);
            let ssh_key = ConnKey {
                peer,
                id: core.registry[&peer]
                    .iter()
                    .find(|c| c.kind == ConnKind::Ssh)
                    .unwrap()
                    .id,
            };
            core.on_event(Event::SshAdmitted {
                key: ssh_key,
                target_service: "ssh".into(),
            });
            let (agent_conn, agent_key) = register_agent(&mut core, peer);
            assert_eq!(
                core.record_served_key(agent_key, served.to_string()),
                Ok(())
            );
            assert!(
                core.registry[&peer]
                    .iter()
                    .any(|c| c.kind == ConnKind::Ssh && !c.admitted_services.is_empty()),
                "the rig: the ssh connection holds an admission"
            );
            conns.insert(peer, (ssh_conn, agent_conn));
        }
        let closes = |peer: &MeshId| (conns[peer].0.closes(), conns[peer].1.closes());
        let revoked = vec![(CLOSE_REVOKED, b"revoked".to_vec())];
        let grant_revoked = vec![(CLOSE_REVOKED, b"grant-revoked".to_vec())];
        // A set of `members` built an hour ago, when every cert in it was in
        // window: the shape of a set installed before a lapse and not yet
        // replaced.
        let set_of = |members: &[([u8; 32], &str)], lapsed: Option<MeshId>| {
            let now = now_unix();
            let certs: Vec<_> = members
                .iter()
                .map(|(id, dev)| {
                    let mut payload = member_payload(*id, dev);
                    if Some(*id) == lapsed {
                        payload.not_after_unix = now - 60;
                    }
                    root.mint(payload).unwrap()
                })
                .collect();
            AuthorizedSet::from_snapshot(
                &root.sign_snapshot(1, &certs, &[]).unwrap(),
                &root.root_public_sec1(),
                now - 3600,
                VerifierPolicy::AllowDevSoftware,
            )
            .unwrap()
        };

        // Row 1, the control: everything covered, every cert in window.
        core.sweep(now_unix());
        for peer in [id_d, id_e, id_f] {
            assert_eq!(closes(&peer), (vec![], vec![]), "row 1: nothing closes");
        }

        // Row 2, the control: E's coverage withdrawn, this seat a member in
        // window.
        ssh.losing.lock().unwrap().insert(id_e);
        agent.revoke(KEY_E);
        core.sweep(now_unix());
        assert_eq!(
            closes(&id_e),
            (grant_revoked.clone(), grant_revoked),
            "row 2: a member seat's coverage loss stays grant-revoked"
        );
        assert_eq!(closes(&id_d), (vec![], vec![]), "row 2: D untouched");

        // Row 3: THIS seat's cert lapsed a minute ago, D's in window; D's
        // coverage withdrawn, as the real handlers withdraw it when the seat
        // proof fails.
        let lapsed = set_of(&members, Some(id_self));
        assert!(
            lapsed.contains(&id_self)
                && !lapsed.contains_at(&id_self, now_unix())
                && lapsed.contains_at(&id_d, now_unix()),
            "the rig: this seat is still IN the installed set but lapsed, D in window"
        );
        *authorized.write().unwrap() = lapsed;
        ssh.losing.lock().unwrap().insert(id_d);
        agent.revoke(KEY_D);
        core.sweep(now_unix());
        assert_eq!(
            closes(&id_d),
            (revoked.clone(), revoked.clone()),
            "row 3: at this seat's own lapse its covered ssh and agent connections close revoked"
        );
        assert_eq!(
            closes(&id_f),
            (vec![], vec![]),
            "row 3: F, which the handler still retains, does not close"
        );

        // Row 4: the record-time re-check, at the same lapse. A fresh served
        // agent connection records a key the handler does not retain; the
        // re-check closes it at once, with no sweep.
        let (late, late_key) = register_agent(&mut core, id_d);
        assert!(late.closes().is_empty(), "the rig: D in window registers");
        assert_eq!(
            core.record_served_key(late_key, KEY_D.to_string()),
            Err(crate::ssh_agent::AgentKeySinkError::ConnectionGone)
        );
        assert_eq!(
            late.closes(),
            revoked,
            "row 4: the record-time re-check closes revoked at this seat's own lapse"
        );
        assert_eq!(
            closes(&id_f),
            (vec![], vec![]),
            "row 4: F, which the handler still retains, does not close"
        );

        // Row 5: a newer set without this seat (every cert in window); F's
        // coverage withdrawn, as the real handlers withdraw it when the seat
        // is unbound.
        let removed = set_of(&members[1..], None);
        assert!(
            !removed.contains(&id_self) && removed.contains_at(&id_f, now_unix()),
            "the rig: this seat is out of the set, F in window"
        );
        *authorized.write().unwrap() = removed;
        ssh.losing.lock().unwrap().insert(id_f);
        agent.revoke(KEY_F);
        core.sweep(now_unix());
        assert_eq!(
            closes(&id_f),
            (revoked.clone(), revoked),
            "row 5: with this seat removed its covered ssh and agent connections close revoked"
        );
    }

    /// rr-891-delta2-1: one instant decides a sweep. The sweep is called at a
    /// synthetic `now` one second past this seat's own `not_after`, while the
    /// wall clock still has the seat in window. Both handlers are asked at
    /// exactly that `now`, never at a clock of their own, and both closes carry
    /// the label this seat's membership gives AT it (`revoked`), not the
    /// wall clock's (`grant-revoked`). The peer is in window at both instants,
    /// so the membership clause closes nothing first.
    #[tokio::test]
    async fn the_sweep_asks_both_handlers_and_labels_at_its_given_instant() {
        /// Retains only while `retain` is set (the rig's setup); records
        /// every instant it is asked at.
        struct AskedSsh {
            asked: std::sync::Mutex<Vec<u64>>,
            retain: std::sync::atomic::AtomicBool,
        }
        #[async_trait::async_trait]
        impl crate::ssh::SshHandler for AskedSsh {
            async fn admit(
                &self,
                _peer: MeshId,
                _set: AuthorizedSet,
                _open: crate::ssh::SshOpen,
            ) -> crate::ssh::SshAdmission {
                crate::ssh::SshAdmission::Refused {
                    reason: "stub".into(),
                }
            }
            fn retains(
                &self,
                _peer: MeshId,
                _set: &AuthorizedSet,
                _target_service: &str,
                now: u64,
            ) -> bool {
                self.asked.lock().unwrap().push(now);
                self.retain.load(std::sync::atomic::Ordering::SeqCst)
            }
            async fn destination_confirmed(&self, _: MeshId, _: SocketAddr, _: SocketAddr) -> bool {
                true
            }
            fn stream_closed(&self, _peer: MeshId, _info: crate::ssh::SshStreamClosed) {}
        }
        /// Retains only while `retain` is set (the rig's setup, the key's
        /// record-time re-check included); records every instant it is asked
        /// at.
        struct AskedAgent {
            asked: std::sync::Mutex<Vec<u64>>,
            retain: std::sync::atomic::AtomicBool,
        }
        #[async_trait::async_trait]
        impl crate::ssh_agent::SshAgentHandler for AskedAgent {
            async fn open(
                &self,
                _peer: MeshId,
                _set: AuthorizedSet,
                _open: crate::ssh_agent::AgentOpen,
            ) -> crate::ssh_agent::AgentOpenVerdict {
                crate::ssh_agent::AgentOpenVerdict::Refused {
                    reason: "stub".into(),
                }
            }
            fn retains_key(
                &self,
                _peer: MeshId,
                _set: &AuthorizedSet,
                _key_fp: &str,
                now: u64,
            ) -> bool {
                self.asked.lock().unwrap().push(now);
                self.retain.load(std::sync::atomic::Ordering::SeqCst)
            }
        }

        const KEY: &str = "SHA256:ddddddddddddddddddddddddddddddddddddddddddd";
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        let ssh = Arc::new(AskedSsh {
            asked: std::sync::Mutex::new(Vec::new()),
            retain: std::sync::atomic::AtomicBool::new(true),
        });
        let agent = Arc::new(AskedAgent {
            asked: std::sync::Mutex::new(Vec::new()),
            retain: std::sync::atomic::AtomicBool::new(true),
        });
        core.ssh_handler = serve(ssh.clone());
        core.ssh_agent_handler = serve(agent.clone());

        // D: a served ssh connection holding an admission and a served agent
        // connection holding a recorded key, through the production events.
        // Both stubs retain through the setup (the key's record-time re-check
        // runs then), and stop before the sweep.
        let ssh_conn = StubConn::with_alpn(id_d, SSH_ALPN);
        core.register_stub(Arc::new(ssh_conn.clone()), Direction::TheyDialed);
        let ssh_key = ConnKey {
            peer: id_d,
            id: core.registry[&id_d]
                .iter()
                .find(|c| c.kind == ConnKind::Ssh)
                .unwrap()
                .id,
        };
        core.on_event(Event::SshAdmitted {
            key: ssh_key,
            target_service: "ssh".into(),
        });
        let agent_conn = StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN);
        core.register_stub(Arc::new(agent_conn.clone()), Direction::TheyDialed);
        let agent_key = ConnKey {
            peer: id_d,
            id: core.registry[&id_d]
                .iter()
                .find(|c| c.kind == ConnKind::SshAgent)
                .unwrap()
                .id,
        };
        assert_eq!(core.record_served_key(agent_key, KEY.to_string()), Ok(()));
        assert_eq!(
            (ssh_conn.closes(), agent_conn.closes()),
            (vec![], vec![]),
            "the rig: nothing has closed before the sweep"
        );

        // This seat's cert ends in ten minutes by the wall clock; D's in
        // thirty days. The sweep runs one second past this seat's end.
        let wall = now_unix();
        let at = wall + 601;
        let certs: Vec<_> = members
            .iter()
            .map(|(id, dev)| {
                let mut payload = member_payload(*id, dev);
                if *id == id_self {
                    payload.not_after_unix = wall + 600;
                }
                root.mint(payload).unwrap()
            })
            .collect();
        let set = AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &certs, &[]).unwrap(),
            &root.root_public_sec1(),
            wall,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        assert!(
            set.contains_at(&id_self, now_unix())
                && !set.contains_at(&id_self, at)
                && set.contains_at(&id_d, at),
            "the rig: this seat is a member by the wall clock, not at `at`; D in window at both"
        );
        *authorized.write().unwrap() = set;
        ssh.retain.store(false, std::sync::atomic::Ordering::SeqCst);
        agent
            .retain
            .store(false, std::sync::atomic::Ordering::SeqCst);
        ssh.asked.lock().unwrap().clear();
        agent.asked.lock().unwrap().clear();

        core.sweep(at);
        assert_eq!(
            *ssh.asked.lock().unwrap(),
            vec![at],
            "the ssh handler is asked at the sweep's instant"
        );
        assert_eq!(
            *agent.asked.lock().unwrap(),
            vec![at],
            "the agent handler is asked at the sweep's instant"
        );
        let revoked = vec![(CLOSE_REVOKED, b"revoked".to_vec())];
        assert_eq!(
            (ssh_conn.closes(), agent_conn.closes()),
            (revoked.clone(), revoked),
            "both closes carry the label this seat's membership gives at the sweep's instant"
        );
    }

    /// rr-891-delta2-1, the record-time re-check's half: `recheck_agent_conn`
    /// judges every term at the instant it is given, as the sweep does. Two
    /// halves, each driven at a synthetic instant one second past a cert's
    /// `not_after` while the wall clock still has that cert in window:
    ///
    /// - THIS SEAT's cert ends (the handler's answer and `own`): the peer is
    ///   in window at both instants, so the membership term closes nothing
    ///   first. The handler is asked once, at exactly that instant, and the
    ///   close carries the label this seat's membership gives AT it
    ///   (`revoked`), not the wall clock's (`grant-revoked`).
    /// - The PEER's cert ends (the peer's membership term): this seat is in
    ///   window at both instants and the handler would retain, so only the
    ///   membership term judged at the given instant closes it. The close
    ///   reads `revoked` and the handler is never asked.
    #[tokio::test]
    async fn the_record_time_recheck_asks_and_labels_at_its_given_instant() {
        /// Retains only while `retain` is set (the rig's setup, the key's own
        /// record-time re-check included); records every instant it is asked
        /// at.
        struct AskedAgent {
            asked: std::sync::Mutex<Vec<u64>>,
            retain: std::sync::atomic::AtomicBool,
        }
        #[async_trait::async_trait]
        impl crate::ssh_agent::SshAgentHandler for AskedAgent {
            async fn open(
                &self,
                _peer: MeshId,
                _set: AuthorizedSet,
                _open: crate::ssh_agent::AgentOpen,
            ) -> crate::ssh_agent::AgentOpenVerdict {
                crate::ssh_agent::AgentOpenVerdict::Refused {
                    reason: "stub".into(),
                }
            }
            fn retains_key(
                &self,
                _peer: MeshId,
                _set: &AuthorizedSet,
                _key_fp: &str,
                now: u64,
            ) -> bool {
                self.asked.lock().unwrap().push(now);
                self.retain.load(std::sync::atomic::Ordering::SeqCst)
            }
        }

        const KEY: &str = "SHA256:eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        let agent = Arc::new(AskedAgent {
            asked: std::sync::Mutex::new(Vec::new()),
            retain: std::sync::atomic::AtomicBool::new(true),
        });
        core.ssh_agent_handler = serve(agent.clone());

        // D: a served agent connection holding a recorded key, through the
        // production event. The stub retains through the setup (the key's
        // own record-time re-check runs then), and stops before the re-check
        // under test.
        let agent_conn = StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN);
        core.register_stub(Arc::new(agent_conn.clone()), Direction::TheyDialed);
        let agent_key = ConnKey {
            peer: id_d,
            id: core.registry[&id_d]
                .iter()
                .find(|c| c.kind == ConnKind::SshAgent)
                .unwrap()
                .id,
        };
        assert_eq!(core.record_served_key(agent_key, KEY.to_string()), Ok(()));
        assert_eq!(
            agent_conn.closes(),
            vec![],
            "the rig: nothing has closed before the re-check"
        );

        // This seat's cert ends in ten minutes by the wall clock; D's in
        // thirty days. The re-check runs one second past this seat's end.
        let wall = now_unix();
        let at = wall + 601;
        let certs: Vec<_> = members
            .iter()
            .map(|(id, dev)| {
                let mut payload = member_payload(*id, dev);
                if *id == id_self {
                    payload.not_after_unix = wall + 600;
                }
                root.mint(payload).unwrap()
            })
            .collect();
        let set = AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &certs, &[]).unwrap(),
            &root.root_public_sec1(),
            wall,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        assert!(
            set.contains_at(&id_self, now_unix())
                && !set.contains_at(&id_self, at)
                && set.contains_at(&id_d, at),
            "the rig: this seat is a member by the wall clock, not at `at`; D in window at both"
        );
        *authorized.write().unwrap() = set;
        agent
            .retain
            .store(false, std::sync::atomic::Ordering::SeqCst);
        agent.asked.lock().unwrap().clear();

        core.recheck_agent_conn(agent_key, at);
        assert_eq!(
            *agent.asked.lock().unwrap(),
            vec![at],
            "the handler is asked once, at the re-check's instant"
        );
        assert_eq!(
            agent_conn.closes(),
            vec![(CLOSE_REVOKED, b"revoked".to_vec())],
            "the close carries the label this seat's membership gives at the re-check's instant"
        );

        // Second half: the PEER's cert ends. A second served agent connection
        // for D records the key while the stub retains (its own record-time
        // re-check runs at the wall clock and spares it).
        agent
            .retain
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let agent_conn2 = StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN);
        core.register_stub(Arc::new(agent_conn2.clone()), Direction::TheyDialed);
        let agent_key2 = ConnKey {
            peer: id_d,
            id: core.registry[&id_d]
                .iter()
                .find(|c| c.kind == ConnKind::SshAgent && c.id != agent_key.id)
                .unwrap()
                .id,
        };
        assert_eq!(core.record_served_key(agent_key2, KEY.to_string()), Ok(()));
        assert_eq!(
            agent_conn2.closes(),
            vec![],
            "the rig: the second connection is open before its re-check"
        );

        // This seat's cert now ends in thirty days; D's in ten minutes by the
        // wall clock. The re-check runs one second past D's end, and the stub
        // still retains: only the peer term at the given instant can close.
        let wall2 = now_unix();
        let at2 = wall2 + 601;
        let certs2: Vec<_> = members
            .iter()
            .map(|(id, dev)| {
                let mut payload = member_payload(*id, dev);
                if *id == id_d {
                    payload.not_after_unix = wall2 + 600;
                }
                root.mint(payload).unwrap()
            })
            .collect();
        let set2 = AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &certs2, &[]).unwrap(),
            &root.root_public_sec1(),
            wall2,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        assert!(
            set2.contains_at(&id_d, now_unix())
                && !set2.contains_at(&id_d, at2)
                && set2.contains_at(&id_self, now_unix())
                && set2.contains_at(&id_self, at2),
            "the rig: D is a member by the wall clock, not at `at2`; this seat in window at both"
        );
        *authorized.write().unwrap() = set2;
        agent.asked.lock().unwrap().clear();

        core.recheck_agent_conn(agent_key2, at2);
        assert_eq!(
            *agent.asked.lock().unwrap(),
            Vec::<u64>::new(),
            "the peer term closes first: the handler is never asked"
        );
        assert_eq!(
            agent_conn2.closes(),
            vec![(CLOSE_REVOKED, b"revoked".to_vec())],
            "the close carries the label the peer's membership gives at the re-check's instant"
        );
    }

    /// gortyn/4.1 P4-10: the WRITE-SITE GUARD, discriminated separately.
    ///
    /// Survival alone cannot prove it: the sweep's own kind and direction
    /// conjuncts independently spare a non-agent or `WeDialed` entry, so a
    /// test that only asserted "it survived" passes with the guard spliced
    /// out. The assertion that catches it is that the entry's record set
    /// stays EMPTY, and that the record is REFUSED (`ConnectionGone`) rather
    /// than silently accepted.
    #[tokio::test]
    async fn the_key_record_guard_refuses_a_non_agent_or_dialed_entry() {
        const KEY: &str = "SHA256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        core.ssh_agent_handler = serve(StubAgent::retaining(&[KEY]));

        // Aim a key record at a PRESENCE entry, and at the seat's own
        // OUTBOUND agent entry. Both are the shapes the guard forbids.
        let presence = StubConn::new(id_d);
        core.register_stub(Arc::new(presence), Direction::TheyDialed);
        let outbound = StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN);
        core.register_stub(Arc::new(outbound), Direction::WeDialed);

        for (label, wanted) in [
            ("presence", ConnKind::Presence),
            ("outbound agent", ConnKind::SshAgent),
        ] {
            let id = core.registry[&id_d]
                .iter()
                .find(|c| {
                    c.kind == wanted
                        && (wanted != ConnKind::SshAgent || c.direction == Direction::WeDialed)
                })
                .expect("the fixture entry")
                .id;
            let key = ConnKey { peer: id_d, id };
            assert_eq!(
                core.record_served_key(key, KEY.to_string()),
                Err(crate::ssh_agent::AgentKeySinkError::ConnectionGone),
                "{label}: the guard must REFUSE, fail-closed — an accepted-but-unrecorded \
                 key would be an unsweepable signature"
            );
            let entry = core.registry[&id_d]
                .iter()
                .find(|c| c.id == id)
                .expect("the entry survives a refused record");
            assert!(
                entry.served_keys.is_empty(),
                "{label}: THE discriminating assertion — the record set must stay EMPTY. \
                 Survival alone is also protected by the sweep's own conjuncts."
            );
        }

        // A vanished entry answers the same way.
        let gone = ConnKey {
            peer: id_d,
            id: u64::MAX,
        };
        assert_eq!(
            core.record_served_key(gone, KEY.to_string()),
            Err(crate::ssh_agent::AgentKeySinkError::ConnectionGone)
        );
    }

    /// gortyn/4.1 P4-10: a connection with ZERO records survives THIS
    /// CLAUSE, even with the handler retaining nothing — nothing has been
    /// served on it, and a new request re-verifies from scratch.
    #[tokio::test]
    async fn an_agent_conn_with_no_served_keys_survives_the_sweep() {
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        // Retains NOTHING: if the clause judged peer-wide rather than
        // per-record, this connection would die.
        core.ssh_agent_handler = serve(StubAgent::retaining(&[]));
        let conn = StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN);
        core.register_stub(Arc::new(conn.clone()), Direction::TheyDialed);
        core.sweep(now_unix());
        assert!(
            conn.closes().is_empty(),
            "zero records means nothing was consumed: the connection survives"
        );
        assert!(core.registry.contains_key(&id_d));
    }

    /// gortyn/4.1 P4-10: the agent clause's OWN kind and direction conjuncts
    /// (future/0140). The record-site guard keeps every non-serving record
    /// set EMPTY, so no test that records through the production event can
    /// reach them — removing the kind conjunct alone left every other test
    /// GREEN. This control bypasses the guard ON PURPOSE, writing a record straight into a
    /// presence, an ssh and an outbound agent entry on the same peer, with the
    /// handler retaining nothing: the sweep must still spare all three.
    #[tokio::test]
    async fn the_agent_clause_spares_a_non_serving_entry_even_holding_a_record() {
        const KEY: &str = "SHA256:ccccccccccccccccccccccccccccccccccccccccccc";
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        core.ssh_agent_handler = serve(StubAgent::retaining(&[]));
        core.ssh_handler = serve(Arc::new(StubSsh {
            admit: false,
            retain: true,
        }));
        let presence = StubConn::new(id_d);
        core.register_stub(Arc::new(presence.clone()), Direction::TheyDialed);
        let ssh = StubConn::with_alpn(id_d, SSH_ALPN);
        core.register_stub(Arc::new(ssh.clone()), Direction::TheyDialed);
        let outbound = StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN);
        core.register_stub(Arc::new(outbound.clone()), Direction::WeDialed);
        for entry in core.registry.get_mut(&id_d).unwrap().iter_mut() {
            entry.served_keys.push(KEY.to_string());
        }

        core.sweep(now_unix());
        for (label, conn) in [
            ("a presence entry", &presence),
            ("an ssh entry", &ssh),
            ("an OUTBOUND agent entry", &outbound),
        ] {
            assert!(
                conn.closes().is_empty(),
                "{label}: the agent clause judges only a serving agent connection, \
                 whatever its record set holds: {:?}",
                conn.closes()
            );
        }
        assert_eq!(
            core.registry[&id_d].len(),
            3,
            "all three are still registered"
        );
    }

    /// gortyn/4.1 P4-10: an install wake that lands BEFORE the key record is
    /// processed is closed by the record-time re-check.
    ///
    /// The inverse ordering of the ordinary one: whichever of the two
    /// reaches the loop first, one of them sweeps with the key visible. Here
    /// coverage is revoked and the wake is delivered FIRST, with no record
    /// yet to act on — so the wake closes nothing, and it is the record's own
    /// re-check that must close the connection and answer `ConnectionGone`,
    /// which is what keeps the upstream from ever being contacted.
    #[tokio::test]
    async fn an_install_wake_before_the_key_record_is_closed_by_the_recheck() {
        const KEY: &str = "SHA256:ccccccccccccccccccccccccccccccccccccccccccc";
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        let agent = StubAgent::retaining(&[KEY]);
        core.ssh_agent_handler = serve(agent.clone());
        let conn = StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN);
        core.register_stub(Arc::new(conn.clone()), Direction::TheyDialed);
        let key = ConnKey {
            peer: id_d,
            id: core.registry[&id_d][0].id,
        };

        // The install lands and its wake sweeps BEFORE the record arrives.
        agent.revoke(KEY);
        core.on_event(Event::GrantSetInstalled);
        assert!(
            conn.closes().is_empty(),
            "the wake has no record to act on yet, so it closes nothing — which is \
             exactly why the record-time re-check has to exist"
        );

        // Now the record arrives. Its own re-check must close the connection
        // and refuse the acknowledgment.
        assert_eq!(
            core.record_served_key(key, KEY.to_string()),
            Err(crate::ssh_agent::AgentKeySinkError::ConnectionGone),
            "the record-time re-check refuses, so the upstream is never contacted"
        );
        assert_eq!(
            conn.closes(),
            vec![(CLOSE_REVOKED, b"grant-revoked".to_vec())],
            "and it closes the connection the install would otherwise have left \
             unsweepable with a signature in flight"
        );
        assert!(!core.registry.contains_key(&id_d));
    }

    /// gortyn/4.6 review F-104: the record-time re-check judges ONLY the
    /// recording connection. Another peer's connection that lost coverage
    /// with no wake is the sweep's to close (the next tick or install wake),
    /// not every signature's — a full sweep per served key ran on the loop,
    /// on the sign's critical path.
    #[tokio::test]
    async fn the_record_time_recheck_judges_only_the_recording_connection() {
        const KEY_D: &str = "SHA256:ddddddddddddddddddddddddddddddddddddddddddd";
        const KEY_E: &str = "SHA256:eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
        let sk = random_secret();
        let (id_self, id_d, id_e) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
            (id_e, "00000000-0000-4000-8000-0000000000ee"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        let agent = StubAgent::retaining(&[KEY_D, KEY_E]);
        core.ssh_agent_handler = serve(agent.clone());
        let mut keys = Vec::new();
        let mut conns = Vec::new();
        for peer in [id_d, id_e] {
            let conn = StubConn::with_alpn(peer, crate::SSH_AGENT_ALPN);
            core.register_stub(Arc::new(conn.clone()), Direction::TheyDialed);
            keys.push(ConnKey {
                peer,
                id: core.registry[&peer][0].id,
            });
            conns.push(conn);
        }
        assert_eq!(core.record_served_key(keys[1], KEY_E.to_string()), Ok(()));

        // E's key loses coverage with no wake; D records a covered key.
        agent.revoke(KEY_E);
        assert_eq!(core.record_served_key(keys[0], KEY_D.to_string()), Ok(()));
        assert!(
            conns[1].closes().is_empty(),
            "D's record must not judge E's connection"
        );
        assert!(conns[0].closes().is_empty());

        // The sweep is what closes E.
        core.sweep(now_unix());
        assert_eq!(
            conns[1].closes(),
            vec![(CLOSE_REVOKED, b"grant-revoked".to_vec())]
        );
        assert!(conns[0].closes().is_empty());
    }

    /// gortyn/4.6 review F-104, round 2: the one-connection record-time
    /// re-check runs the sweep's MEMBERSHIP and RELAY-CEILING clauses too,
    /// not only key coverage, and the first clause's second question, the
    /// peer's capability key. Each row changes that one fact with NO wake
    /// and no sweep, then records a covered key: the record must be refused
    /// and the connection closed with that clause's own reason.
    #[tokio::test]
    async fn the_record_time_recheck_runs_the_membership_and_ceiling_clauses() {
        const KEY: &str = "SHA256:ddddddddddddddddddddddddddddddddddddddddddd";
        for clause in ["membership", "capability key", "ceiling"] {
            let sk = random_secret();
            let (id_self, id_d) = (
                *sk.public().as_bytes(),
                *random_secret().public().as_bytes(),
            );
            let root = MeshRoot::generate();
            let me = (id_self, "00000000-0000-4000-8000-00000000d5e1");
            let snap1 = snapshot_bytes(
                &root,
                1,
                &[me, (id_d, "00000000-0000-4000-8000-0000000000dd")],
                &[],
            );
            let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
            let transport = Arc::new(
                IrohTransport::bind_local(
                    sk,
                    vec![PRESENCE_ALPN.to_vec()],
                    AdmissionHook::new(authorized.clone()),
                )
                .await
                .unwrap()
                .0,
            );
            let mut core = det_core(
                transport,
                authorized.clone(),
                root.root_public_sec1(),
                id_self,
                None,
            );
            assert!(
                core.try_install(&snap1, SnapshotSource::File, now_unix())
                    .installed()
            );
            core.ssh_agent_handler = serve(StubAgent::retaining(&[KEY]));
            // The ceiling row's connection rides a relay; the other rows'
            // do not, so the ceiling clause cannot be what closes them
            // (the install already activated a ceiling with no relays).
            let path = if clause == "ceiling" {
                PathMetrics {
                    path_kind: PathKind::Relay,
                    rtt_ms: Some(1.0),
                    relay_url: Some("https://127.0.0.1:9777".into()),
                    path_changes: 0,
                }
            } else {
                PathMetrics::default()
            };
            let conn = StubConn {
                alpn: crate::SSH_AGENT_ALPN.to_vec(),
                ..StubConn::with_metrics(id_d, path)
            };
            core.register_stub(Arc::new(conn.clone()), Direction::TheyDialed);
            let key = ConnKey {
                peer: id_d,
                id: core.registry[&id_d][0].id,
            };
            let expected = match clause {
                "membership" => {
                    // D omitted, with no install event and no sweep.
                    *authorized.write().unwrap() = set_from(
                        &snapshot_bytes(&root, 2, &[me], &[]),
                        &root.root_public_sec1(),
                    );
                    (CLOSE_REVOKED, b"revoked".to_vec())
                }
                "capability key" => {
                    // D stays a member; its slot empties.
                    let members = [me, (id_d, "00000000-0000-4000-8000-0000000000dd")];
                    *authorized.write().unwrap() = set_from(
                        &snapshot_bytes_keyless(&root, 2, &members, &[id_d]),
                        &root.root_public_sec1(),
                    );
                    (CLOSE_REVOKED, b"revoked".to_vec())
                }
                _ => {
                    // A ceiling that admits no relay, set with no sweep (the
                    // install's own is the same; set explicitly so the row
                    // does not depend on that).
                    *core.ceiling.write().unwrap() = RelayCeiling {
                        epoch: 1,
                        effective: vec![],
                        bootstrap_self: None,
                    };
                    (5, b"relay-deauthorized".to_vec())
                }
            };
            assert!(conn.closes().is_empty(), "{clause}: nothing swept yet");
            assert_eq!(
                core.record_served_key(key, KEY.to_string()),
                Err(crate::ssh_agent::AgentKeySinkError::ConnectionGone),
                "{clause}: the record-time re-check must refuse"
            );
            assert_eq!(conn.closes(), vec![expected], "{clause}");
        }
    }

    /// gortyn/4.1: an install wake sweeps an agent connection IMMEDIATELY,
    /// without waiting for a poll tick (the `GrantSetInstalled` parity the
    /// ssh clause already has).
    #[tokio::test]
    async fn an_install_wake_sweeps_an_agent_conn_without_a_tick() {
        const KEY: &str = "SHA256:ddddddddddddddddddddddddddddddddddddddddddd";
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        let agent = StubAgent::retaining(&[KEY]);
        core.ssh_agent_handler = serve(agent.clone());
        let conn = StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN);
        core.register_stub(Arc::new(conn.clone()), Direction::TheyDialed);
        let key = ConnKey {
            peer: id_d,
            id: core.registry[&id_d][0].id,
        };
        assert_eq!(core.record_served_key(key, KEY.to_string()), Ok(()));
        assert!(conn.closes().is_empty());

        agent.revoke(KEY);
        core.on_event(Event::GrantSetInstalled);
        assert_eq!(
            conn.closes(),
            vec![(CLOSE_REVOKED, b"grant-revoked".to_vec())],
            "the install wake sweeps immediately; the tick is only the backstop"
        );
    }

    /// gortyn/4.1: retention is KEY-granular — a connection that served two
    /// keys survives losing coverage for NEITHER, dies on losing EITHER, and
    /// a connection serving a still-covered key is spared while its
    /// neighbour dies.
    #[tokio::test]
    async fn agent_retention_is_key_granular_across_connections() {
        const KEEP: &str = "SHA256:eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
        const LOSE: &str = "SHA256:fffffffffffffffffffffffffffffffffffffffffff";
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        let agent = StubAgent::retaining(&[KEEP, LOSE]);
        core.ssh_agent_handler = serve(agent.clone());

        let keeper = StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN);
        core.register_stub(Arc::new(keeper.clone()), Direction::TheyDialed);
        let keeper_key = ConnKey {
            peer: id_d,
            id: core.registry[&id_d].last().unwrap().id,
        };
        let loser = StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN);
        core.register_stub(Arc::new(loser.clone()), Direction::TheyDialed);
        let loser_key = ConnKey {
            peer: id_d,
            id: core.registry[&id_d].last().unwrap().id,
        };
        // The connection that served BOTH keys: the clause's `any` is what it
        // exercises — under `all` it would outlive the omission of one.
        let both = StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN);
        core.register_stub(Arc::new(both.clone()), Direction::TheyDialed);
        let both_key = ConnKey {
            peer: id_d,
            id: core.registry[&id_d].last().unwrap().id,
        };
        assert_eq!(core.record_served_key(keeper_key, KEEP.to_string()), Ok(()));
        assert_eq!(core.record_served_key(loser_key, LOSE.to_string()), Ok(()));
        assert_eq!(core.record_served_key(both_key, KEEP.to_string()), Ok(()));
        assert_eq!(core.record_served_key(both_key, LOSE.to_string()), Ok(()));

        core.sweep(now_unix());
        for (name, conn) in [("keeper", &keeper), ("loser", &loser), ("both", &both)] {
            assert!(
                conn.closes().is_empty(),
                "{name} survives a sweep that lost coverage for NEITHER key"
            );
        }

        agent.revoke(LOSE);
        core.sweep(now_unix());
        assert_eq!(
            both.closes(),
            vec![(CLOSE_REVOKED, b"grant-revoked".to_vec())],
            "a connection that served two keys dies on losing EITHER"
        );
        assert_eq!(
            loser.closes(),
            vec![(CLOSE_REVOKED, b"grant-revoked".to_vec())],
            "the connection that served the omitted key dies"
        );
        assert!(
            keeper.closes().is_empty(),
            "the connection serving a still-covered key is SPARED: retention is per KEY, \
             not per peer"
        );
    }

    /// register()'s ssh routing (gortyn/1.1 serving + gortyn/2.1 P2-1
    /// dialing) — the fail-closed family's ssh member. Serving OFF refuses
    /// the INBOUND leg; the OUTBOUND leg registers `Serving::Nothing`
    /// regardless of the handler (inference's `Direction::WeDialed`
    /// exemption, which ssh gained with the dialer: a dialer-only seat has
    /// no handler and its dial-leg connections must still be supervised);
    /// serving ON registers `ConnKind::Ssh` inbound.
    ///
    /// This family's shape does NOT prove the sweep clause's scoping — every
    /// assertion in it concerns the kind under test, so an ssh clone passes
    /// whether the clause is scoped or registry-wide. That obligation is
    /// discharged by
    /// `the_grant_sweep_kills_a_coverage_lost_ssh_conn_and_spares_every_other_kind`,
    /// whose discriminating assertion is complementary: a NON-ssh connection
    /// survives. The direction conjunct's own discriminator is
    /// `the_grant_sweep_is_target_side_by_direction_and_spares_the_dialers_own_conn`.
    #[tokio::test]
    async fn register_routes_ssh_fail_closed_inbound_and_registers_the_outbound_dial_leg() {
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed(),
            "the epoch-1 base install"
        );

        // NOTE: `register()` is called directly, so `AdmissionHook` never
        // runs — this exercises the ROUTING arm alone. dev-d being a member
        // keeps the fixture honest but proves nothing here; the admission
        // half is `ssh_alpn_never_offered_by_a_live_supervisor`'s job.
        let inbound = StubConn::with_alpn(id_d, SSH_ALPN);
        core.register_stub(Arc::new(inbound.clone()), Direction::TheyDialed);
        assert_eq!(
            inbound.closes(),
            vec![(CLOSE_PROTOCOL_ERROR, b"ssh-not-served".to_vec())]
        );
        assert!(!core.registry.contains_key(&id_d));

        // The dial leg REGISTERS with no handler (gortyn/2.1 P2-1 — the
        // inference `WeDialed` exemption's ssh twin): a dialer-only seat
        // never configures a handler, and its outbound connection must be
        // supervised (membership + ceiling sweeps) from before first use.
        let outbound = StubConn::with_alpn(id_d, SSH_ALPN);
        core.register_stub(Arc::new(outbound.clone()), Direction::WeDialed);
        assert!(
            outbound.closes().is_empty(),
            "the outbound dial leg registers without a serving handler"
        );
        let dial_entry = core.registry[&id_d]
            .iter()
            .find(|c| c.kind == ConnKind::Ssh)
            .expect("the dial leg routed to ConnKind::Ssh");
        assert_eq!(dial_entry.direction, Direction::WeDialed);
        assert!(
            dial_entry.admitted_services.is_empty(),
            "an outbound entry never carries admissions"
        );
        let dial_key = ConnKey {
            peer: id_d,
            id: dial_entry.id,
        };
        core.terminate(dial_key, Input::LocalShutdown, None);
        assert!(!core.registry.contains_key(&id_d));

        // The reserved name stays distinguishable from a genuinely unknown
        // one — that distinction is what the routing-chain arm buys, and the
        // unknown-ALPN arm is unchanged.
        let bogus = StubConn::with_alpn(id_d, b"proxenos/bogus/1");
        core.register_stub(Arc::new(bogus.clone()), Direction::TheyDialed);
        assert_eq!(
            bogus.closes(),
            vec![(CLOSE_PROTOCOL_ERROR, b"unexpected-alpn".to_vec())]
        );
        assert!(!core.registry.contains_key(&id_d));

        // Serving ON: registered as Ssh, with no admissions yet.
        core.ssh_handler = serve(Arc::new(StubSsh {
            admit: true,
            retain: true,
        }));
        let on = StubConn::with_alpn(id_d, SSH_ALPN);
        core.register_stub(Arc::new(on.clone()), Direction::TheyDialed);
        assert!(on.closes().is_empty(), "a member's ssh conn registers");
        let entry = core.registry[&id_d]
            .iter()
            .find(|c| c.kind == ConnKind::Ssh)
            .expect("routed to ConnKind::Ssh");
        assert!(
            entry.admitted_services.is_empty(),
            "registration admits nothing — only an accepted STREAM does"
        );
    }

    /// A stub ssh handler with fixed answers, for the routing + sweep arms.
    struct StubSsh {
        admit: bool,
        retain: bool,
    }

    #[async_trait::async_trait]
    impl crate::ssh::SshHandler for StubSsh {
        async fn admit(
            &self,
            _peer: MeshId,
            _set: AuthorizedSet,
            _open: crate::ssh::SshOpen,
        ) -> crate::ssh::SshAdmission {
            if self.admit {
                crate::ssh::SshAdmission::Accepted {
                    host_keys: vec![],
                    destination: ([127, 0, 0, 1], 1).into(),
                }
            } else {
                crate::ssh::SshAdmission::Refused {
                    reason: "no_grant_set".into(),
                }
            }
        }

        fn retains(
            &self,
            _peer: MeshId,
            _set: &AuthorizedSet,
            _target_service: &str,
            _now: u64,
        ) -> bool {
            self.retain
        }

        async fn destination_confirmed(&self, _: MeshId, _: SocketAddr, _: SocketAddr) -> bool {
            true
        }
        fn stream_closed(&self, _peer: MeshId, _info: crate::ssh::SshStreamClosed) {}
    }

    /// **The landmine test** (gortyn/1.1). The grant-coverage sweep clause is
    /// scoped to `ConnKind::Ssh`; unscoped it applies `ssh-admission` policy
    /// to EVERY connection kind, and presence/stoa/coord/inference are not
    /// grant-covered in the general case — so the blast radius is the whole
    /// mesh.
    ///
    /// The assertion that catches that is NOT the ssh connection's own
    /// teardown: the `register_routes_*_fail_closed_and_the_sweep_covers_it`
    /// family's shape passes whether the clause is scoped or registry-wide,
    /// because every assertion in it concerns the kind under test. The
    /// discriminating half is COMPLEMENTARY and lives here — a live coord
    /// connection on the SAME peer, with the SAME `retains` -> false handler
    /// answering, must still be REGISTERED after the sweep. No earlier test in
    /// this tree asserted anything of the kind.
    #[tokio::test]
    async fn the_grant_sweep_kills_a_coverage_lost_ssh_conn_and_spares_every_other_kind() {
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        // Coverage is present while the admission events are recorded. The
        // test then revokes it before the explicit tick under test.
        core.ssh_handler = serve(Arc::new(StubSsh {
            admit: true,
            retain: true,
        }));
        core.coord = Some(Arc::new(CoordServerState::new(
            root.root_public_sec1(),
            authorized.clone(),
            core.installed.clone(),
        )));

        // Two live connections on the SAME still-member peer: one ssh with a
        // recorded admission, one coord. Same peer so the kill cannot be
        // attributed to membership, and a non-ssh kind so the scoping is what
        // is under test.
        let ssh_conn = StubConn::with_alpn(id_d, SSH_ALPN);
        core.register_stub(Arc::new(ssh_conn.clone()), Direction::TheyDialed);
        let coord_conn = StubConn::with_alpn(id_d, COORD_ALPN);
        core.register_stub(Arc::new(coord_conn.clone()), Direction::TheyDialed);
        let ssh_key = ConnKey {
            peer: id_d,
            id: core.registry[&id_d]
                .iter()
                .find(|c| c.kind == ConnKind::Ssh)
                .expect("the ssh conn registered")
                .id,
        };
        let coord_key = ConnKey {
            peer: id_d,
            id: core.registry[&id_d]
                .iter()
                .find(|c| c.kind == ConnKind::Coord)
                .expect("the coord conn registered")
                .id,
        };
        // The admission the sweep re-checks. Delivered the way the serve task
        // delivers it, through the loop's own event arm.
        core.on_event(Event::SshAdmitted {
            key: ssh_key,
            target_service: "ssh".into(),
        });
        // The SAME event aimed at the coord connection. This is what makes the
        // scoping testable at all: the grant clause only fires on a non-empty
        // `admitted_services`, so a coord entry that accepted this write would
        // then be swept exactly like the ssh one. The record-site guard
        // refuses it.
        core.on_event(Event::SshAdmitted {
            key: coord_key,
            target_service: "ssh".into(),
        });
        assert!(
            core.registry[&id_d]
                .iter()
                .find(|c| c.kind == ConnKind::Coord)
                .unwrap()
                .admitted_services
                .is_empty(),
            "only a ConnKind::Ssh connection may carry admitted services"
        );
        assert_eq!(
            core.registry[&id_d]
                .iter()
                .find(|c| c.kind == ConnKind::Ssh)
                .unwrap()
                .admitted_services,
            vec!["ssh".to_string()]
        );

        core.ssh_handler = serve(Arc::new(StubSsh {
            admit: true,
            retain: false,
        }));
        // No membership change and no epoch advance: the ONLY thing that can
        // close anything on this tick is the grant clause.
        core.on_tick(None, now_unix());

        assert_eq!(
            ssh_conn.closes(),
            vec![(CLOSE_REVOKED, b"grant-revoked".to_vec())],
            "the coverage-lost ssh conn is torn down, and its reason bytes are \
             distinguishable from membership revocation's b\"revoked\""
        );
        // THE discriminating assertion.
        assert!(
            coord_conn.closes().is_empty(),
            "a NON-ssh connection must survive the grant sweep — an unscoped \
             clause would apply ssh admission policy to every kind and close \
             nearly every connection on the mesh"
        );
        assert!(
            core.registry
                .get(&id_d)
                .is_some_and(|v| v.iter().any(|c| c.kind == ConnKind::Coord)),
            "the coord conn stays REGISTERED"
        );
        assert!(
            core.registry[&id_d].iter().all(|c| c.kind != ConnKind::Ssh),
            "the ssh conn is gone from the registry"
        );
    }

    /// **The direction conjunct's discriminator (gortyn/2.1 P2-1).** The
    /// grant-coverage clause is TARGET-SIDE: it re-checks a grant whose
    /// subject is the SERVING seat, so a dialer's own outbound ssh connection
    /// must never be judged by the dialer's plane — a seat that both serves
    /// and dials would otherwise tear down its own healthy dial leg the
    /// moment its handler stops retaining.
    ///
    /// Production keeps an outbound entry's `admitted_services` EMPTY (the
    /// `Event::SshAdmitted` record-site guard refuses `WeDialed` writes), so
    /// the conjunct is belt-and-braces there — this test therefore INJECTS
    /// the state the guard forbids, the landmine-test idiom: only a
    /// non-empty list makes the conjunct observable at all. Splice the
    /// `Direction::TheyDialed` conjunct out of the grant clause and the
    /// spared-dialer assertion fails.
    ///
    /// Three acts: the record-site guard refuses the `WeDialed` write; the
    /// grant sweep spares the injected dialer entry while killing the
    /// serving-side control on the SAME peer (the instrument fires); the
    /// kind-agnostic membership sweep still kills the dialer entry (the
    /// dialer is not exempt from teardown, only from GRANT judgment).
    #[tokio::test]
    async fn the_grant_sweep_is_target_side_by_direction_and_spares_the_dialers_own_conn() {
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        // Epoch 2 drops dev-d: the membership-sweep act.
        let snap2 = snapshot_bytes(&root, 2, &members[..1], &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        // A handler that retains NOTHING: every recorded admission the grant
        // clause judges is coverage-lost.
        core.ssh_handler = serve(Arc::new(StubSsh {
            admit: true,
            retain: false,
        }));

        // The serving-side control: a TheyDialed ssh conn with a recorded
        // admission, on the same peer — proves the clause still fires.
        let served = StubConn::with_alpn(id_d, SSH_ALPN);
        core.register_stub(Arc::new(served.clone()), Direction::TheyDialed);
        let served_key = ConnKey {
            peer: id_d,
            id: core.registry[&id_d]
                .iter()
                .find(|c| c.direction == Direction::TheyDialed)
                .expect("the serving conn registered")
                .id,
        };

        // The dialer's own outbound conn, injected directly (the raced-insert
        // idiom) so its id is known and no serve task exists for it.
        let dialed = StubConn::with_alpn(id_d, SSH_ALPN);
        let machine = ConnMachine::new(core.thresholds());
        core.registry.entry(id_d).or_default().push(SupervisedConn {
            id: 777,
            conn: Held::Usable(Arc::new(dialed.clone())),
            direction: Direction::WeDialed,
            kind: ConnKind::Ssh,
            machine,
            admitted_services: Vec::new(),
            served_keys: Vec::new(),
            seat_closing: CancellationToken::new(),
            last_rtt: None,
        });
        let dialed_key = ConnKey {
            peer: id_d,
            id: 777,
        };

        // Act 1 — the record-site guard: an admission aimed at the WeDialed
        // entry is REFUSED, so production can never construct the state the
        // conjunct exists for.
        core.on_event(Event::SshAdmitted {
            key: dialed_key,
            target_service: "ssh".into(),
        });
        assert!(
            core.registry[&id_d]
                .iter()
                .find(|c| c.id == 777)
                .unwrap()
                .admitted_services
                .is_empty(),
            "only a serving-side (TheyDialed) ssh connection may record admissions"
        );
        // The control's admission goes through the same arm and IS recorded.
        core.on_event(Event::SshAdmitted {
            key: served_key,
            target_service: "ssh".into(),
        });
        // The recording sweep already ran (retain: false): the control is
        // gone before the explicit tick below — assert its close now.
        assert_eq!(
            served.closes(),
            vec![(CLOSE_REVOKED, b"grant-revoked".to_vec())],
            "the serving-side control is torn down — the instrument fires"
        );

        // Act 2 — inject the forbidden state and sweep: the direction
        // conjunct alone now stands between the dialer's conn and the grant
        // clause. No membership change, no epoch advance, handler retains
        // nothing.
        core.with_entry(dialed_key, |e| {
            e.admitted_services.push("ssh".to_string());
        });
        core.on_tick(None, now_unix());
        assert!(
            dialed.closes().is_empty(),
            "the grant clause is target-side by direction: the dialer's own \
             WeDialed conn is never judged by the dialer's plane"
        );
        assert!(
            core.registry
                .get(&id_d)
                .is_some_and(|v| v.iter().any(|c| c.id == 777)),
            "the dialer entry stays REGISTERED through the grant sweep"
        );

        // Act 3 — the kind-agnostic membership clause still covers it: the
        // dialer is exempt from grant JUDGMENT, not from teardown.
        core.on_tick(Some(snap2), now_unix());
        assert_eq!(
            dialed.closes(),
            vec![(CLOSE_REVOKED, b"revoked".to_vec())],
            "membership revocation tears the dialer entry down like any kind"
        );
        assert!(!core.registry.contains_key(&id_d));
    }

    /// A `MeshConn` stub whose `open_stream` hands out pre-seeded in-memory
    /// streams (the wire_tests `DuplexConn` shape, from the DIALER's side):
    /// the cached-conn arm of the dial leg opens streams rather than
    /// accepting them. Empty = a dying conn (`open_stream` errs, the
    /// fall-through trigger). Records closes like `StubConn`.
    #[derive(Clone)]
    struct SeededConn {
        peer: MeshId,
        alpn: Vec<u8>,
        streams: Arc<std::sync::Mutex<Vec<Box<dyn MeshStream>>>>,
        closes: Arc<std::sync::Mutex<CloseRecord>>,
    }

    impl SeededConn {
        fn new(peer: MeshId, streams: Vec<Box<dyn MeshStream>>) -> Self {
            Self::with_alpn(peer, SSH_ALPN, streams)
        }

        fn with_alpn(peer: MeshId, alpn: &[u8], streams: Vec<Box<dyn MeshStream>>) -> Self {
            Self {
                peer,
                alpn: alpn.to_vec(),
                streams: Arc::new(std::sync::Mutex::new(streams)),
                closes: Arc::new(std::sync::Mutex::new(Vec::new())),
            }
        }
    }

    #[async_trait::async_trait]
    impl MeshConn for SeededConn {
        fn peer_id(&self) -> MeshId {
            self.peer
        }
        fn alpn(&self) -> Vec<u8> {
            self.alpn.clone()
        }
        fn path(&self) -> PathMetrics {
            PathMetrics::default()
        }
        fn rx_datagrams(&self) -> u64 {
            0
        }
        async fn open_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            // Guard dropped before any await (Send-future discipline).
            let next = self.streams.lock().unwrap().pop();
            next.ok_or_else(|| MeshError::Stream("seeded streams exhausted".into()))
        }
        async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            std::future::pending().await
        }
        fn close(&self, code: u32, reason: &[u8]) {
            self.closes.lock().unwrap().push((code, reason.to_vec()));
        }
        async fn closed(&self) -> CloseCause {
            std::future::pending().await
        }
    }

    /// **Ordering A of the async-evidence pair (gortyn/2.1 P2-2): a mid-dial
    /// revocation tears the fresh conn down at registration.** The dial
    /// leg's register-before-first-use send lands `Event::SshOutbound` in
    /// the loop, whose `register()` insert-then-check re-reads the CURRENT
    /// set — a peer revoked between the address resolution and the
    /// registration is closed immediately, killing the stream the leg would
    /// open next. Splice the `SshOutbound` arm to a no-op and the close
    /// assertion fails (the conn would idle unregistered, unsupervised).
    #[tokio::test]
    async fn an_ssh_outbound_conn_from_a_revoked_peer_is_torn_down_at_register() {
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        // dev-d is NOT a member: the mid-dial revocation's end state.
        let members = [(id_self, "00000000-0000-4000-8000-00000000d5e1")];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );

        let conn = StubConn::with_alpn(id_d, SSH_ALPN);
        let (registered, registration) = oneshot::channel();
        core.on_event(Event::SshOutbound {
            conn: core.dialed(Arc::new(conn.clone())),
            stale: None,
            registered,
        });
        assert!(
            registration.await.unwrap().is_none(),
            "the completion acknowledgment refuses a connection removed by the current-set check"
        );
        assert_eq!(
            conn.closes(),
            vec![(CLOSE_REVOKED, b"revoked".to_vec())],
            "insert-then-check tears down a revoked peer's fresh dial conn"
        );
        assert!(
            !core.registry.contains_key(&id_d),
            "the torn-down entry does not linger in the registry"
        );
    }

    /// Two cold dials can finish their physical QUIC handshakes before the
    /// loop handles either `SshOutbound`. Both legs are held at the
    /// registration acknowledgment, then the first event chooses candidate
    /// A and the second must choose that SAME registered Arc. Each leg opens
    /// its own stream without a supervisor waiter queue; candidate B is
    /// closed unused. Remove the canonical-selection arm and this leaves two
    /// registry entries and consumes B's seeded stream.
    #[tokio::test]
    async fn concurrent_cold_ssh_candidates_share_one_registered_connection() {
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snapshot = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snapshot, SnapshotSource::File, now_unix())
                .installed()
        );

        let (_a_far_one, a_near_one) = tokio::io::duplex(64);
        let (_a_far_two, a_near_two) = tokio::io::duplex(64);
        let (_b_far, b_near) = tokio::io::duplex(64);
        let candidate_a = SeededConn::new(
            id_d,
            vec![
                Box::new(PlainMeshStream::new(a_near_one)) as Box<dyn MeshStream>,
                Box::new(PlainMeshStream::new(a_near_two)) as Box<dyn MeshStream>,
            ],
        );
        let candidate_b = SeededConn::new(
            id_d,
            vec![Box::new(PlainMeshStream::new(b_near)) as Box<dyn MeshStream>],
        );
        let conn_a: Arc<dyn MeshConn> = Arc::new(candidate_a.clone());
        let conn_b: Arc<dyn MeshConn> = Arc::new(candidate_b.clone());
        let (loop_tx, mut loop_rx) = mpsc::channel(2);

        let open_a = {
            let conn = core.dialed(conn_a.clone());
            let tx = loop_tx.clone();
            tokio::spawn(async move { crate::ssh::open_registered_stream(conn, None, &tx).await })
        };
        let event_a = tokio::time::timeout(Duration::from_secs(5), loop_rx.recv())
            .await
            .expect("candidate A reaches the registration boundary")
            .expect("the synthetic supervisor channel stays open");
        let open_b = {
            let conn = core.dialed(conn_b.clone());
            let tx = loop_tx.clone();
            tokio::spawn(async move { crate::ssh::open_registered_stream(conn, None, &tx).await })
        };
        let event_b = tokio::time::timeout(Duration::from_secs(5), loop_rx.recv())
            .await
            .expect("candidate B reaches the registration boundary")
            .expect("the synthetic supervisor channel stays open");
        assert!(!open_a.is_finished() && !open_b.is_finished());
        assert_eq!(candidate_a.streams.lock().unwrap().len(), 2);
        assert_eq!(candidate_b.streams.lock().unwrap().len(), 1);

        core.on_event(event_a);
        core.on_event(event_b);
        let (selected_a, stream_a) = tokio::time::timeout(Duration::from_secs(5), open_a)
            .await
            .expect("candidate A opens after registration")
            .unwrap()
            .unwrap();
        let (selected_b, stream_b) = tokio::time::timeout(Duration::from_secs(5), open_b)
            .await
            .expect("candidate B reuses A without serializing behind its stream")
            .unwrap()
            .unwrap();
        assert!(Arc::ptr_eq(&selected_a, &conn_a));
        assert!(Arc::ptr_eq(&selected_b, &conn_a));
        drop((stream_a, stream_b));

        let outbound: Vec<_> = core.registry[&id_d]
            .iter()
            .filter(|c| c.kind == ConnKind::Ssh && c.direction == Direction::WeDialed)
            .collect();
        assert_eq!(outbound.len(), 1, "one canonical outbound ssh entry");
        assert!(Arc::ptr_eq(outbound[0].conn.usable().unwrap(), &conn_a));
        assert!(
            candidate_a.streams.lock().unwrap().is_empty(),
            "both independent opens multiplex on candidate A"
        );
        assert_eq!(
            candidate_b.streams.lock().unwrap().len(),
            1,
            "the losing physical candidate is never used"
        );
        assert_eq!(
            candidate_b.closes.lock().unwrap().as_slice(),
            &[(CLOSE_SHUTDOWN, b"ssh-cache-coalesced".to_vec())]
        );
    }

    /// gortyn/4.3 P4-44d, the agent twin of the ssh ordering-A pin: **a
    /// revoked peer's fresh agent connection is torn down at register.** The
    /// dial leg's register-before-first-use send lands `Event::AgentOutbound`
    /// in the loop, whose `register()` insert-then-check re-reads the CURRENT
    /// set, so a key-holding seat revoked between address resolution and
    /// registration never carries one agent frame. Splice the `AgentOutbound`
    /// arm to acknowledge the candidate without selecting it and the close
    /// assertion fails.
    #[tokio::test]
    async fn an_agent_outbound_conn_from_a_revoked_peer_is_torn_down_at_register() {
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        // dev-d is NOT a member: the mid-dial revocation's end state.
        let members = [(id_self, "00000000-0000-4000-8000-00000000d5e1")];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );

        let conn = StubConn::with_alpn(id_d, crate::SSH_AGENT_ALPN);
        let (registered, registration) = oneshot::channel();
        core.on_event(Event::AgentOutbound {
            conn: core.dialed(Arc::new(conn.clone())),
            stale: None,
            registered,
        });
        assert!(
            registration.await.unwrap().is_none(),
            "the completion acknowledgment refuses a connection removed by the current-set check"
        );
        assert_eq!(
            conn.closes(),
            vec![(CLOSE_REVOKED, b"revoked".to_vec())],
            "insert-then-check tears down a revoked peer's fresh agent conn"
        );
        assert!(
            !core.registry.contains_key(&id_d),
            "the torn-down entry does not linger in the registry"
        );
    }

    /// gortyn/4.3 P4-44b, the supervisor half: two cold agent dials can both
    /// finish their QUIC handshakes before the loop handles either
    /// `AgentOutbound`. The first event registers candidate A and the second
    /// must select that SAME Arc, so every forwarding door on this seat shares
    /// ONE supervised connection to the key-holding seat — which is what makes
    /// the key-holding seat's per-peer stream bound a bound on this seat, and
    /// its sweep one teardown. Candidate B is closed unused. Remove the
    /// canonical-selection arm and this leaves two registry entries and
    /// consumes B's seeded stream.
    #[tokio::test]
    async fn concurrent_cold_agent_candidates_share_one_registered_connection() {
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snapshot = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snapshot, SnapshotSource::File, now_unix())
                .installed()
        );

        let (_a_far_one, a_near_one) = tokio::io::duplex(64);
        let (_a_far_two, a_near_two) = tokio::io::duplex(64);
        let (_b_far, b_near) = tokio::io::duplex(64);
        let candidate_a = SeededConn::with_alpn(
            id_d,
            crate::SSH_AGENT_ALPN,
            vec![
                Box::new(PlainMeshStream::new(a_near_one)) as Box<dyn MeshStream>,
                Box::new(PlainMeshStream::new(a_near_two)) as Box<dyn MeshStream>,
            ],
        );
        let candidate_b = SeededConn::with_alpn(
            id_d,
            crate::SSH_AGENT_ALPN,
            vec![Box::new(PlainMeshStream::new(b_near)) as Box<dyn MeshStream>],
        );
        let conn_a: Arc<dyn MeshConn> = Arc::new(candidate_a.clone());
        let conn_b: Arc<dyn MeshConn> = Arc::new(candidate_b.clone());
        let (loop_tx, mut loop_rx) = mpsc::channel(2);

        let open_a = {
            let conn = core.dialed(conn_a.clone());
            let tx = loop_tx.clone();
            tokio::spawn(
                async move { crate::ssh_agent::open_registered_stream(conn, None, &tx).await },
            )
        };
        let event_a = tokio::time::timeout(Duration::from_secs(5), loop_rx.recv())
            .await
            .expect("candidate A reaches the registration boundary")
            .expect("the synthetic supervisor channel stays open");
        let open_b = {
            let conn = core.dialed(conn_b.clone());
            let tx = loop_tx.clone();
            tokio::spawn(
                async move { crate::ssh_agent::open_registered_stream(conn, None, &tx).await },
            )
        };
        let event_b = tokio::time::timeout(Duration::from_secs(5), loop_rx.recv())
            .await
            .expect("candidate B reaches the registration boundary")
            .expect("the synthetic supervisor channel stays open");
        assert!(!open_a.is_finished() && !open_b.is_finished());
        assert_eq!(candidate_a.streams.lock().unwrap().len(), 2);
        assert_eq!(candidate_b.streams.lock().unwrap().len(), 1);

        core.on_event(event_a);
        core.on_event(event_b);
        let (selected_a, stream_a) = tokio::time::timeout(Duration::from_secs(5), open_a)
            .await
            .expect("candidate A opens after registration")
            .unwrap()
            .unwrap();
        let (selected_b, stream_b) = tokio::time::timeout(Duration::from_secs(5), open_b)
            .await
            .expect("candidate B reuses A without serializing behind its stream")
            .unwrap()
            .unwrap();
        assert!(Arc::ptr_eq(&selected_a, &conn_a));
        assert!(Arc::ptr_eq(&selected_b, &conn_a));
        drop((stream_a, stream_b));

        let outbound: Vec<_> = core.registry[&id_d]
            .iter()
            .filter(|c| c.kind == ConnKind::SshAgent && c.direction == Direction::WeDialed)
            .collect();
        assert_eq!(outbound.len(), 1, "one canonical outbound agent entry");
        assert!(Arc::ptr_eq(outbound[0].conn.usable().unwrap(), &conn_a));
        assert!(
            candidate_a.streams.lock().unwrap().is_empty(),
            "both independent opens multiplex on candidate A"
        );
        assert_eq!(
            candidate_b.streams.lock().unwrap().len(),
            1,
            "the losing physical candidate is never used"
        );
        assert_eq!(
            candidate_b.closes.lock().unwrap().as_slice(),
            &[(CLOSE_SHUTDOWN, b"agent-cache-coalesced".to_vec())]
        );
    }

    /// `QUIC_MAX_IDLE` mirrors iroh's transport connection idle timeout (the
    /// name is from the vendored 1.2.0 it was written against); an iroh or
    /// noq version move that changes it (or an iroh that starts setting it)
    /// must move the constant too, or the after-sleep retirement cuts live
    /// connections (a longer timeout) or misses dead ones (a shorter one).
    /// Read from the config that the endpoints bind with, which keeps iroh's
    /// value.
    #[test]
    fn quic_max_idle_is_the_vendored_transport_default() {
        let config = format!("{:?}", proxenos_ipc::mesh_transport_config());
        let expected = format!("max_idle_timeout: Some({})", QUIC_MAX_IDLE.as_millis());
        assert!(
            config.contains(&expected),
            "the endpoints' idle timeout moved: expected `{expected}` in {config}"
        );
    }

    /// owed/release-readiness/t13/12 (D2, rr-t13-12-11; the agent half by the
    /// operator's ruling of 2026-10-29, rr-t13-12-16): a host sleep past
    /// `QUIC_MAX_IDLE` retires EXACTLY the cached outbound ssh and agent
    /// connections, each through its own stale close, so the next dial is
    /// cold. A sleep at or under the bound (30 s exactly: the inequality is
    /// strict) retires nothing. Inbound ssh and agent connections and an
    /// outbound inference connection are never touched at any length.
    #[tokio::test]
    async fn a_host_sleep_past_the_quic_idle_timeout_retires_only_the_dial_caches() {
        for (case, slept, retired) in [
            ("10 s", Duration::from_secs(10), false),
            ("30 s exactly", QUIC_MAX_IDLE, false),
            ("31 s", Duration::from_secs(31), true),
            ("an hour", Duration::from_secs(3600), true),
        ] {
            let sk = random_secret();
            let (id_self, id_d) = (
                *sk.public().as_bytes(),
                *random_secret().public().as_bytes(),
            );
            let root = MeshRoot::generate();
            let members = [
                (id_self, "00000000-0000-4000-8000-00000000d5e1"),
                (id_d, "00000000-0000-4000-8000-0000000000dd"),
            ];
            let snapshot = snapshot_bytes(&root, 1, &members, &[]);
            let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
            let transport = Arc::new(
                IrohTransport::bind_local(
                    sk,
                    vec![PRESENCE_ALPN.to_vec()],
                    AdmissionHook::new(authorized.clone()),
                )
                .await
                .unwrap()
                .0,
            );
            let mut core = det_core(
                transport,
                authorized.clone(),
                root.root_public_sec1(),
                id_self,
                None,
            );
            assert!(
                core.try_install(&snapshot, SnapshotSource::File, now_unix())
                    .installed()
            );
            // An inbound ssh connection registers only on a serving seat.
            core.ssh_handler = serve(Arc::new(StubSsh {
                admit: false,
                retain: true,
            }));
            core.ssh_agent_handler = serve(StubAgent::retaining(&[]));

            let cached = SeededConn::new(id_d, vec![]);
            let inbound_ssh = SeededConn::new(id_d, vec![]);
            let inference = SeededConn::with_alpn(id_d, INFERENCE_ALPN, vec![]);
            let agent = SeededConn::with_alpn(id_d, SSH_AGENT_ALPN, vec![]);
            let inbound_agent = SeededConn::with_alpn(id_d, SSH_AGENT_ALPN, vec![]);
            assert!(core.register_stub(Arc::new(cached.clone()), Direction::WeDialed));
            assert!(core.register_stub(Arc::new(inbound_ssh.clone()), Direction::TheyDialed));
            assert!(core.register_stub(Arc::new(inference.clone()), Direction::WeDialed));
            assert!(core.register_stub(Arc::new(agent.clone()), Direction::WeDialed));
            assert!(core.register_stub(Arc::new(inbound_agent.clone()), Direction::TheyDialed));

            core.on_event(Event::HostResumed { slept });

            assert_eq!(
                core.live_dialed_ssh(id_d).is_none(),
                retired,
                "{case}: the cached ssh conn is retired iff the sleep passed the bound"
            );
            assert_eq!(
                core.live_dialed_agent(id_d).is_none(),
                retired,
                "{case}: the cached agent conn is retired iff the sleep passed the bound"
            );
            for (conn, close) in [(&cached, "ssh-cache-stale"), (&agent, "agent-cache-stale")] {
                let expected: CloseRecord = if retired {
                    vec![(CLOSE_SHUTDOWN, close.as_bytes().to_vec())]
                } else {
                    Vec::new()
                };
                assert_eq!(
                    conn.closes.lock().unwrap().as_slice(),
                    expected.as_slice(),
                    "{case}"
                );
            }
            for (name, other) in [
                ("inbound ssh", &inbound_ssh),
                ("inbound agent", &inbound_agent),
                ("inference", &inference),
            ] {
                assert!(
                    other.closes.lock().unwrap().is_empty(),
                    "{case}: the {name} conn is never touched"
                );
            }
        }
    }

    /// A canonical can die after it is selected but before `open_stream`.
    /// Keep the fresh candidate alive until that open succeeds; on failure,
    /// re-submit it with the exact failed Arc. The loop then removes only
    /// that stale entry and registers the candidate before opening it. A
    /// mutant that closes the candidate at first selection, or that ignores
    /// the stale token and keeps reselecting the dead entry, fails this pin.
    /// The second half sends the OLD stale token after replacement and proves
    /// pointer identity protects the newer canonical from a late retry.
    #[tokio::test]
    async fn a_fresh_candidate_replaces_the_exact_canonical_that_fails_to_open() {
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snapshot = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snapshot, SnapshotSource::File, now_unix())
                .installed()
        );

        let stale = SeededConn::new(id_d, vec![]);
        let stale_conn: Arc<dyn MeshConn> = Arc::new(stale.clone());
        assert!(core.register_stub(stale_conn.clone(), Direction::WeDialed));
        let (_far_one, near_one) = tokio::io::duplex(64);
        let (_far_two, near_two) = tokio::io::duplex(64);
        let candidate = SeededConn::new(
            id_d,
            vec![
                Box::new(PlainMeshStream::new(near_one)) as Box<dyn MeshStream>,
                Box::new(PlainMeshStream::new(near_two)) as Box<dyn MeshStream>,
            ],
        );
        let candidate_conn: Arc<dyn MeshConn> = Arc::new(candidate.clone());
        let (loop_tx, mut loop_rx) = mpsc::channel(2);
        let open = {
            let conn = core.dialed(candidate_conn.clone());
            let tx = loop_tx.clone();
            tokio::spawn(async move { crate::ssh::open_registered_stream(conn, None, &tx).await })
        };

        let first = tokio::time::timeout(Duration::from_secs(5), loop_rx.recv())
            .await
            .expect("the fresh candidate reaches its first selection")
            .expect("the synthetic supervisor channel stays open");
        assert!(
            matches!(&first, Event::SshOutbound { stale: None, .. }),
            "the candidate has not sampled the current canonical yet"
        );
        core.on_event(first);

        let retry = tokio::time::timeout(Duration::from_secs(5), loop_rx.recv())
            .await
            .expect("failed canonical open re-submits the candidate")
            .expect("the synthetic supervisor channel stays open");
        match &retry {
            Event::SshOutbound { conn, stale, .. } => {
                assert!(conn.is(&candidate_conn));
                assert!(
                    stale
                        .as_ref()
                        .is_some_and(|failed| Arc::ptr_eq(failed, &stale_conn)),
                    "replacement evidence names the exact failed canonical"
                );
            }
            _ => panic!("expected the retried SshOutbound"),
        }
        assert_eq!(
            candidate.streams.lock().unwrap().len(),
            2,
            "the fallback remains unused until replacement registration"
        );
        core.on_event(retry);

        let (selected, stream) = tokio::time::timeout(Duration::from_secs(5), open)
            .await
            .expect("the registered fallback opens within the bound")
            .unwrap()
            .unwrap();
        assert!(Arc::ptr_eq(&selected, &candidate_conn));
        drop(stream);
        assert_eq!(
            stale.closes.lock().unwrap().as_slice(),
            &[(CLOSE_SHUTDOWN, b"ssh-cache-stale".to_vec())]
        );
        assert!(candidate.closes.lock().unwrap().is_empty());

        // A second leg was already carrying evidence that stale_conn failed,
        // but its retry arrives only after candidate_conn replaced it. Exact
        // Arc identity must select the newer canonical, never evict it merely
        // because the event carries SOME stale token.
        let (_late_far, late_near) = tokio::io::duplex(64);
        let late_candidate = SeededConn::new(
            id_d,
            vec![Box::new(PlainMeshStream::new(late_near)) as Box<dyn MeshStream>],
        );
        let late_conn: Arc<dyn MeshConn> = Arc::new(late_candidate.clone());
        let late_open = {
            let conn = core.dialed(late_conn.clone());
            let stale = stale_conn.clone();
            let tx = loop_tx.clone();
            tokio::spawn(
                async move { crate::ssh::open_registered_stream(conn, Some(stale), &tx).await },
            )
        };
        let late_retry = tokio::time::timeout(Duration::from_secs(5), loop_rx.recv())
            .await
            .expect("the late retry reaches canonical selection")
            .expect("the synthetic supervisor channel stays open");
        core.on_event(late_retry);
        let (late_selected, late_stream) = tokio::time::timeout(Duration::from_secs(5), late_open)
            .await
            .expect("the late retry joins the newer canonical")
            .unwrap()
            .unwrap();
        assert!(
            Arc::ptr_eq(&late_selected, &candidate_conn),
            "an old stale token cannot replace the newer canonical"
        );
        drop(late_stream);
        assert!(candidate.streams.lock().unwrap().is_empty());
        assert_eq!(
            late_candidate.streams.lock().unwrap().len(),
            1,
            "the late physical candidate is never used"
        );
        assert_eq!(
            late_candidate.closes.lock().unwrap().as_slice(),
            &[(CLOSE_SHUTDOWN, b"ssh-cache-coalesced".to_vec())]
        );
        assert!(candidate.closes.lock().unwrap().is_empty());
        let outbound: Vec<_> = core.registry[&id_d]
            .iter()
            .filter(|c| c.kind == ConnKind::Ssh && c.direction == Direction::WeDialed)
            .collect();
        assert_eq!(outbound.len(), 1);
        assert!(Arc::ptr_eq(
            outbound[0].conn.usable().unwrap(),
            &candidate_conn
        ));
    }

    /// gortyn/4.6 review F-57: the AGENT dial leg's twin of
    /// `a_fresh_candidate_replaces_the_exact_canonical_that_fails_to_open` —
    /// the agent leg carries its own copy of the ssh leg's logic
    /// (`crate::ssh_agent::open_registered_stream`, `select_dialed_agent`), which
    /// only liveness tests reached. The ssh test's doc, verbatim:
    ///
    /// A canonical can die after it is selected but before `open_stream`.
    /// Keep the fresh candidate alive until that open succeeds; on failure,
    /// re-submit it with the exact failed Arc. The loop then removes only
    /// that stale entry and registers the candidate before opening it. A
    /// mutant that closes the candidate at first selection, or that ignores
    /// the stale token and keeps reselecting the dead entry, fails this pin.
    /// The second half sends the OLD stale token after replacement and proves
    /// pointer identity protects the newer canonical from a late retry.
    #[tokio::test]
    async fn a_fresh_agent_candidate_replaces_the_exact_canonical_that_fails_to_open() {
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snapshot = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snapshot, SnapshotSource::File, now_unix())
                .installed()
        );

        let stale = SeededConn::with_alpn(id_d, crate::SSH_AGENT_ALPN, vec![]);
        let stale_conn: Arc<dyn MeshConn> = Arc::new(stale.clone());
        assert!(core.register_stub(stale_conn.clone(), Direction::WeDialed));
        let (_far_one, near_one) = tokio::io::duplex(64);
        let (_far_two, near_two) = tokio::io::duplex(64);
        let candidate = SeededConn::with_alpn(
            id_d,
            crate::SSH_AGENT_ALPN,
            vec![
                Box::new(PlainMeshStream::new(near_one)) as Box<dyn MeshStream>,
                Box::new(PlainMeshStream::new(near_two)) as Box<dyn MeshStream>,
            ],
        );
        let candidate_conn: Arc<dyn MeshConn> = Arc::new(candidate.clone());
        let (loop_tx, mut loop_rx) = mpsc::channel(2);
        let open = {
            let conn = core.dialed(candidate_conn.clone());
            let tx = loop_tx.clone();
            tokio::spawn(
                async move { crate::ssh_agent::open_registered_stream(conn, None, &tx).await },
            )
        };

        let first = tokio::time::timeout(Duration::from_secs(5), loop_rx.recv())
            .await
            .expect("the fresh candidate reaches its first selection")
            .expect("the synthetic supervisor channel stays open");
        assert!(
            matches!(&first, Event::AgentOutbound { stale: None, .. }),
            "the candidate has not sampled the current canonical yet"
        );
        core.on_event(first);

        let retry = tokio::time::timeout(Duration::from_secs(5), loop_rx.recv())
            .await
            .expect("failed canonical open re-submits the candidate")
            .expect("the synthetic supervisor channel stays open");
        match &retry {
            Event::AgentOutbound { conn, stale, .. } => {
                assert!(conn.is(&candidate_conn));
                assert!(
                    stale
                        .as_ref()
                        .is_some_and(|failed| Arc::ptr_eq(failed, &stale_conn)),
                    "replacement evidence names the exact failed canonical"
                );
            }
            _ => panic!("expected the retried AgentOutbound"),
        }
        assert_eq!(
            candidate.streams.lock().unwrap().len(),
            2,
            "the fallback remains unused until replacement registration"
        );
        core.on_event(retry);

        let (selected, stream) = tokio::time::timeout(Duration::from_secs(5), open)
            .await
            .expect("the registered fallback opens within the bound")
            .unwrap()
            .unwrap();
        assert!(Arc::ptr_eq(&selected, &candidate_conn));
        drop(stream);
        assert_eq!(
            stale.closes.lock().unwrap().as_slice(),
            &[(CLOSE_SHUTDOWN, b"agent-cache-stale".to_vec())]
        );
        assert!(candidate.closes.lock().unwrap().is_empty());

        // A second leg was already carrying evidence that stale_conn failed,
        // but its retry arrives only after candidate_conn replaced it. Exact
        // Arc identity must select the newer canonical, never evict it merely
        // because the event carries SOME stale token.
        let (_late_far, late_near) = tokio::io::duplex(64);
        let late_candidate = SeededConn::with_alpn(
            id_d,
            crate::SSH_AGENT_ALPN,
            vec![Box::new(PlainMeshStream::new(late_near)) as Box<dyn MeshStream>],
        );
        let late_conn: Arc<dyn MeshConn> = Arc::new(late_candidate.clone());
        let late_open = {
            let conn = core.dialed(late_conn.clone());
            let stale = stale_conn.clone();
            let tx = loop_tx.clone();
            tokio::spawn(async move {
                crate::ssh_agent::open_registered_stream(conn, Some(stale), &tx).await
            })
        };
        let late_retry = tokio::time::timeout(Duration::from_secs(5), loop_rx.recv())
            .await
            .expect("the late retry reaches canonical selection")
            .expect("the synthetic supervisor channel stays open");
        core.on_event(late_retry);
        let (late_selected, late_stream) = tokio::time::timeout(Duration::from_secs(5), late_open)
            .await
            .expect("the late retry joins the newer canonical")
            .unwrap()
            .unwrap();
        assert!(
            Arc::ptr_eq(&late_selected, &candidate_conn),
            "an old stale token cannot replace the newer canonical"
        );
        drop(late_stream);
        assert!(candidate.streams.lock().unwrap().is_empty());
        assert_eq!(
            late_candidate.streams.lock().unwrap().len(),
            1,
            "the late physical candidate is never used"
        );
        assert_eq!(
            late_candidate.closes.lock().unwrap().as_slice(),
            &[(CLOSE_SHUTDOWN, b"agent-cache-coalesced".to_vec())]
        );
        assert!(candidate.closes.lock().unwrap().is_empty());
        let outbound: Vec<_> = core.registry[&id_d]
            .iter()
            .filter(|c| c.kind == ConnKind::SshAgent && c.direction == Direction::WeDialed)
            .collect();
        assert_eq!(outbound.len(), 1);
        assert!(Arc::ptr_eq(
            outbound[0].conn.usable().unwrap(),
            &candidate_conn
        ));
    }

    /// **The dial arm's cache hit (gortyn/2.1 P2-2): a live `WeDialed` ssh
    /// registry entry is handed to the leg, and no fresh dial happens.** The
    /// injected entry's conn carries a seeded stream whose far end runs the
    /// serving half of the handshake; the peer id is deliberately
    /// UNREACHABLE over the live transport, so a mutant that misses the
    /// cache fresh-dials into `FIRST_FRAME_TIMEOUT` (30 s) and fails this
    /// test's 5 s bound — a conviction, never a `mutant_timeout`. Splice
    /// `live_dialed_ssh` to `None` and the bound fails the same way.
    #[tokio::test]
    async fn the_ssh_dial_arm_hands_the_leg_the_live_cached_dialed_conn() {
        const UUID_D: &str = "00000000-0000-4000-8000-0000000000dd";
        const HK: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFakeFakeFake";
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, UUID_D),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );

        // The live cached conn: injected directly (the raced-insert idiom),
        // seeded with one duplex stream whose far end serves the handshake.
        let (mut theirs, ours) = tokio::io::duplex(64 * 1024);
        let cached = SeededConn::new(
            id_d,
            vec![Box::new(PlainMeshStream::new(ours)) as Box<dyn MeshStream>],
        );
        let far_end = tokio::spawn(async move {
            let open: crate::ssh::SshOpenFrame =
                crate::coord::read_frame(&mut theirs).await.unwrap();
            assert_eq!(open.target_service, "ssh");
            crate::coord::write_frame(
                &mut theirs,
                &crate::ssh::SshDecision {
                    body: Some(crate::ssh::ssh_decision::Body::Accepted(
                        crate::ssh::SshAccepted {
                            host_keys: vec![HK.into()],
                        },
                    )),
                },
            )
            .await
            .unwrap();
            // The raw phase: prove the returned stream is THIS stream.
            let mut buf = [0u8; 4];
            tokio::io::AsyncReadExt::read_exact(&mut theirs, &mut buf)
                .await
                .unwrap();
            tokio::io::AsyncWriteExt::write_all(&mut theirs, &buf)
                .await
                .unwrap();
        });
        let machine = ConnMachine::new(core.thresholds());
        core.registry.entry(id_d).or_default().push(SupervisedConn {
            id: 777,
            conn: Held::Usable(Arc::new(cached.clone())),
            direction: Direction::WeDialed,
            kind: ConnKind::Ssh,
            machine,
            admitted_services: Vec::new(),
            served_keys: Vec::new(),
            seat_closing: CancellationToken::new(),
            last_rtt: None,
        });

        let (reply, rx) = tokio::sync::oneshot::channel();
        core.on_event(Event::SshDial {
            peer_device_uuid: UUID_D.into(),
            target_service: "ssh".into(),
            reply,
        });
        let mut dialed = tokio::time::timeout(Duration::from_secs(5), rx)
            .await
            .expect("a cache hit resolves without a fresh dial")
            .unwrap()
            .expect("the cached-conn handshake succeeds");
        assert_eq!(dialed.host_keys, vec![HK.to_string()]);
        assert!(
            dialed.reused,
            "the arm's cache hit reports the stream as riding the existing conn"
        );
        tokio::io::AsyncWriteExt::write_all(&mut dialed.stream, b"ping")
            .await
            .unwrap();
        let mut echo = [0u8; 4];
        tokio::time::timeout(
            Duration::from_secs(5),
            tokio::io::AsyncReadExt::read_exact(&mut dialed.stream, &mut echo),
        )
        .await
        .expect("the raw phase answers within the bound")
        .unwrap();
        assert_eq!(&echo, b"ping", "raw bytes cross the cached conn's stream");
        far_end.await.unwrap();
        assert!(
            cached.closes.lock().unwrap().is_empty(),
            "a cache hit never closes the cached conn"
        );
    }

    /// The dial arm's membership gate (gortyn/2.1 P2-2): a device uuid with
    /// no endpoint in the installed set refuses `UnknownPeer` in the loop —
    /// before any address resolution or dial-leg spawn.
    #[tokio::test]
    async fn an_ssh_dial_for_an_unknown_peer_refuses_without_dialing() {
        let sk = random_secret();
        let id_self = *sk.public().as_bytes();
        let root = MeshRoot::generate();
        let members = [(id_self, "00000000-0000-4000-8000-00000000d5e1")];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );

        let (reply, rx) = tokio::sync::oneshot::channel();
        core.on_event(Event::SshDial {
            peer_device_uuid: "00000000-0000-4000-8000-0000000000ee".into(),
            target_service: "ssh".into(),
            reply,
        });
        match tokio::time::timeout(Duration::from_secs(5), rx)
            .await
            .expect("the refusal is synchronous in the loop")
            .unwrap()
        {
            Err(MeshCallError::UnknownPeer(uuid)) => {
                assert_eq!(uuid, "00000000-0000-4000-8000-0000000000ee");
            }
            other => panic!("expected UnknownPeer, got {:?}", other.map(|_| ())),
        }
    }

    /// gortyn/5.3, the kickoff's Q6 — a MEASUREMENT, recorded before either
    /// door gained its self rung: what the dial arm does with THIS seat's own
    /// device uuid. It is a member, so the loop resolves an audience (itself)
    /// and spawns the dial leg; the transport then refuses to connect to its
    /// own endpoint (measured 2026-09-27: `Unreachable("mesh dial: Connecting
    /// to ourself is not supported")`, at once) — which the daemon maps to
    /// `SshDialError::Unavailable`, the tag-102 door's `unavailable`. So
    /// without the rung a self-dial costs a spawned leg and answers a
    /// misleading "unreachable" rather than naming the mistake; both doors
    /// now refuse it before the seam (P5-15, and the branch's row 6c).
    #[tokio::test]
    async fn an_ssh_dial_for_this_seats_own_uuid_spawns_a_leg_the_transport_refuses() {
        const UUID_SELF: &str = "00000000-0000-4000-8000-00000000d5e1";
        let sk = random_secret();
        let id_self = *sk.public().as_bytes();
        let root = MeshRoot::generate();
        let members = [(id_self, UUID_SELF)];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );

        let (reply, rx) = tokio::sync::oneshot::channel();
        core.on_event(Event::SshDial {
            peer_device_uuid: UUID_SELF.into(),
            target_service: "ssh".into(),
            reply,
        });
        match tokio::time::timeout(Duration::from_secs(40), rx)
            .await
            .expect("the dial leg answers within its first-frame bound")
            .unwrap()
        {
            Err(MeshCallError::Unreachable(_)) => {}
            other => panic!("expected Unreachable, got {:?}", other.map(|_| ())),
        }
    }

    /// The THIRD composition site (gortyn/2.1 P2-2 — stoa/inference mint
    /// resolution and now ssh dials share `address_for_peer`): an
    /// out-of-ceiling static-peer hint strips at the chokepoint on the ssh
    /// dial path, tap-observed. The strip itself is
    /// `mint_for_peer_strips_out_of_ceiling_hints_once_per_epoch`'s
    /// obligation; this pins that the SSH arm resolves through the SAME
    /// chokepoint rather than reading the static entry raw.
    #[tokio::test]
    async fn an_ssh_dial_resolves_addresses_through_the_ceiling_chokepoint() {
        const UUID_D: &str = "00000000-0000-4000-8000-0000000000dd";
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, UUID_D),
        ];
        // The installed relay set IS the ceiling: 9092 in, everything else out.
        let snap =
            snapshot_bytes_with_relays(&root, 1, &members, &[("fsn1", "https://127.0.0.1:9092")]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        let (tap_tx, mut tap) = mpsc::unbounded_channel();
        core.tap = Some(tap_tx);
        core.static_peers = vec![StaticPeer {
            id: id_d,
            relay_url: Some("https://127.0.0.1:9777".into()),
            hints: vec![],
        }];
        // Install WITHOUT a tick: a tick composes derived dial targets,
        // which would spend this (peer, epoch)'s once-per-epoch strip tap
        // before the arm under test runs.
        assert!(
            core.try_install(&snap, SnapshotSource::File, now_unix())
                .installed()
        );
        while tap.try_recv().is_ok() {}

        // The leg is spawned against an unreachable peer and never resolves
        // within this test; the chokepoint tap is the observation.
        let (reply, _rx) = tokio::sync::oneshot::channel();
        core.on_event(Event::SshDial {
            peer_device_uuid: UUID_D.into(),
            target_service: "ssh".into(),
            reply,
        });
        assert_eq!(
            tap.try_recv().ok(),
            Some(TapEvent::RelayHintStripped {
                peer: id_d,
                url: "https://127.0.0.1:9777".into(),
            }),
            "the ssh dial's address resolution passes the ceiling chokepoint"
        );
    }

    /// An ssh connection with ZERO recorded admissions SURVIVES a sweep whose
    /// handler retains nothing. Nothing has been consumed on it, and any new
    /// stream re-admits from scratch through `verify_against` — so tearing it
    /// down would be a refusal with no operation to refuse.
    #[tokio::test]
    async fn an_ssh_conn_with_no_admissions_survives_the_grant_sweep() {
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        core.ssh_handler = serve(Arc::new(StubSsh {
            admit: true,
            retain: false,
        }));

        let conn = StubConn::with_alpn(id_d, SSH_ALPN);
        core.register_stub(Arc::new(conn.clone()), Direction::TheyDialed);
        core.on_tick(None, now_unix());
        assert!(
            conn.closes().is_empty(),
            "a connection that has admitted nothing has consumed nothing"
        );
        assert!(core.registry.contains_key(&id_d));
    }

    /// The `Event::GrantSetInstalled` arm (gortyn/1.1 Chunk D, ADR 0029
    /// decision 4): the daemon's grant-set install gate fires it after
    /// swapping the plane's installed set, and the loop sweeps IMMEDIATELY.
    /// No tick runs anywhere in this test and no membership changes, so the
    /// teardown can only be the arm's own sweep — splice the arm's `sweep()`
    /// call out and the coverage-lost stream outlives the wake.
    #[tokio::test]
    async fn a_grant_set_install_wake_sweeps_immediately_without_a_tick() {
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        // Coverage is present when the stream is admitted. It flips to gone
        // immediately before the install wake under test.
        core.ssh_handler = serve(Arc::new(StubSsh {
            admit: true,
            retain: true,
        }));
        core.coord = Some(Arc::new(CoordServerState::new(
            root.root_public_sec1(),
            authorized.clone(),
            core.installed.clone(),
        )));

        // One ssh conn with a recorded admission, one non-ssh conn on the
        // same peer — the wake must inherit the sweep's scoping, not just
        // its trigger.
        let ssh_conn = StubConn::with_alpn(id_d, SSH_ALPN);
        core.register_stub(Arc::new(ssh_conn.clone()), Direction::TheyDialed);
        let coord_conn = StubConn::with_alpn(id_d, COORD_ALPN);
        core.register_stub(Arc::new(coord_conn.clone()), Direction::TheyDialed);
        let ssh_key = ConnKey {
            peer: id_d,
            id: core.registry[&id_d]
                .iter()
                .find(|c| c.kind == ConnKind::Ssh)
                .expect("the ssh conn registered")
                .id,
        };
        core.on_event(Event::SshAdmitted {
            key: ssh_key,
            target_service: "ssh".into(),
        });
        assert!(
            ssh_conn.closes().is_empty(),
            "nothing closed yet — the wake, not admission or registration, is \
             what is under test"
        );

        core.ssh_handler = serve(Arc::new(StubSsh {
            admit: true,
            retain: false,
        }));
        core.on_event(Event::GrantSetInstalled);

        assert_eq!(
            ssh_conn.closes(),
            vec![(CLOSE_REVOKED, b"grant-revoked".to_vec())],
            "the wake sweeps immediately — a signed revocation never waits \
             out a poll tick"
        );
        assert!(
            coord_conn.closes().is_empty(),
            "the wake runs THE sweep, scoping included — a non-ssh conn \
             survives it exactly as it survives the tick's"
        );
    }

    /// The inverse ordering of the install-wake path: an async admission may
    /// verify against the old set, then a revoking install can reach the loop
    /// before the serve task enqueues `SshAdmitted`. The wake sees no recorded
    /// service and correctly spares the connection; processing the admission
    /// must then recheck retention and close it without waiting for a tick.
    #[tokio::test]
    async fn an_install_wake_before_ssh_admitted_is_closed_by_the_admission_recheck() {
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        core.ssh_handler = serve(Arc::new(StubSsh {
            admit: true,
            retain: false,
        }));

        let ssh_conn = StubConn::with_alpn(id_d, SSH_ALPN);
        core.register_stub(Arc::new(ssh_conn.clone()), Direction::TheyDialed);
        let ssh_key = ConnKey {
            peer: id_d,
            id: core.registry[&id_d]
                .iter()
                .find(|c| c.kind == ConnKind::Ssh)
                .expect("the ssh conn registered")
                .id,
        };

        core.on_event(Event::GrantSetInstalled);
        assert!(
            ssh_conn.closes().is_empty(),
            "the early wake cannot revoke an admission the loop has not recorded"
        );

        core.on_event(Event::SshAdmitted {
            key: ssh_key,
            target_service: "ssh".into(),
        });
        assert_eq!(
            ssh_conn.closes(),
            vec![(CLOSE_REVOKED, b"grant-revoked".to_vec())],
            "recording the overtaken admission rechecks the current set immediately"
        );
        assert!(
            !core.registry.contains_key(&id_d),
            "the inverse ordering closes and removes the connection without a tick"
        );
    }

    /// The daemon-facing handle maps onto exactly the wake event — pinned
    /// here because [`GrantSweepClient`] is the one piece of this path a
    /// daemon-side test cannot observe (`Event` is crate-private).
    #[tokio::test]
    async fn the_grant_sweep_client_sends_the_wake_event() {
        let (tx, mut rx) = mpsc::channel(1);
        GrantSweepClient { tx }.grant_set_installed().await;
        assert!(matches!(rx.recv().await, Some(Event::GrantSetInstalled)));
    }

    /// The `Event::InboundPublish` arm (byzantion/5.4): the ONE gate with
    /// `SnapshotSource::Publish`, the IMMEDIATE sweep on install
    /// (coordinator-source parity — no tick involved), the disposition
    /// riding back on the oneshot, and the byte-identical re-publish
    /// emitting NOTHING on the MeshEvent feed.
    #[tokio::test]
    async fn inbound_publish_installs_sweeps_immediately_and_replies() {
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let snap2 = snapshot_bytes(
            &root,
            2,
            &members,
            &["00000000-0000-4000-8000-0000000000dd"],
        );
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            Some(ev_tx),
        );
        core.coord = Some(Arc::new(CoordServerState::new(
            root.root_public_sec1(),
            authorized.clone(),
            core.installed.clone(),
        )));
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );
        while ev_rx.try_recv().is_ok() {} // drain the base install's events

        // A registered presence conn for the peer the publish revokes.
        let conn = StubConn::new(id_d);
        core.register_stub(Arc::new(conn.clone()), Direction::TheyDialed);
        assert!(conn.closes().is_empty());

        // The installing publish: disposition back, sweep BEFORE the reply
        // (no tick ran), the seat's own transition on the feed.
        let (reply, mut rx) = oneshot::channel();
        core.on_event(Event::InboundPublish {
            bytes: snap2.clone(),
            reply,
        });
        assert_eq!(
            rx.try_recv().unwrap(),
            InstallDisposition::Installed { epoch: 2 }
        );
        assert_eq!(
            conn.closes(),
            vec![(CLOSE_REVOKED, b"revoked".to_vec())],
            "the immediate sweep — a published revocation never waits out a tick"
        );
        assert!(matches!(
            ev_rx.try_recv(),
            Ok(MeshEvent::SnapshotInstalled {
                epoch: 2,
                source: "publish",
                ..
            })
        ));
        assert!(matches!(
            ev_rx.try_recv(),
            Ok(MeshEvent::PeerRemoved { .. })
        ));

        // Byte-identical re-publish: the silent idempotent arm — nothing on
        // the feed (the ZDR re-publish posture).
        let (reply, mut rx) = oneshot::channel();
        core.on_event(Event::InboundPublish {
            bytes: snap2,
            reply,
        });
        assert_eq!(
            rx.try_recv().unwrap(),
            InstallDisposition::AlreadyCurrent { epoch: 2 }
        );
        assert!(ev_rx.try_recv().is_err(), "AlreadyCurrent emits nothing");

        // A stale publish: refused with the rollback disposition, attributed
        // `publish` on the feed like the other sources.
        let (reply, mut rx) = oneshot::channel();
        core.on_event(Event::InboundPublish {
            bytes: snap1,
            reply,
        });
        assert_eq!(
            rx.try_recv().unwrap(),
            InstallDisposition::RollbackRefused {
                current: 2,
                candidate: 1
            }
        );
        assert!(matches!(
            ev_rx.try_recv(),
            Ok(MeshEvent::SnapshotRejected {
                source: "publish",
                ..
            })
        ));
    }

    /// The disposition table (byzantion/5.4 — the mesh half of the
    /// install-gate parity suite; agora's table + the wire-parity test in
    /// `proxenos-agora/tests/coord.rs` drive the SAME case family): exact
    /// classifications for every arm of the shared vocabulary.
    #[tokio::test]
    async fn install_gate_classifies_the_disposition_table() {
        let sk = random_secret();
        let id_self = *sk.public().as_bytes();
        let root = MeshRoot::generate();
        let members = [(id_self, "00000000-0000-4000-8000-00000000d5e1")];
        let snap = |e: u64, revoke: bool| {
            let revoked: &[&str] = if revoke {
                &["00000000-0000-4000-8000-00000000d5e1"]
            } else {
                &[]
            };
            snapshot_bytes(&root, e, &members, revoked)
        };
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized,
            root.root_public_sec1(),
            id_self,
            None,
        );
        let install = |core: &mut SupervisorCore, bytes: &[u8]| {
            core.try_install(bytes, SnapshotSource::Publish, now_unix())
        };

        // Garbage → decode failure.
        assert!(matches!(
            install(&mut core, b"not a snapshot"),
            InstallDisposition::Invalid { reason } if reason.starts_with("decode:")
        ));
        // Tampered → verification failure, fail closed.
        let mut tampered = snap(2, false);
        let last = tampered.len() - 1;
        tampered[last] ^= 0xff;
        assert!(matches!(
            install(&mut core, &tampered),
            InstallDisposition::Invalid { reason } if reason.starts_with("verify:")
        ));
        // Foreign authority → verification failure.
        let other = MeshRoot::generate();
        let foreign = {
            let certs: Vec<_> = members
                .iter()
                .map(|(id, dev)| other.mint(member_payload(*id, dev)).unwrap())
                .collect();
            other
                .sign_snapshot(2, &certs, &[])
                .expect("sign snapshot")
                .encode_to_vec()
        };
        assert!(matches!(
            install(&mut core, &foreign),
            InstallDisposition::Invalid { reason } if reason.starts_with("verify:")
        ));
        // Strictly greater → installs. Minted once: the byte-identical
        // replay below must be these bytes, and a mint stamps `now_unix()`
        // into `not_after`, so a re-mint across a second boundary differs.
        let snap2 = snap(2, false);
        assert_eq!(
            install(&mut core, &snap2),
            InstallDisposition::Installed { epoch: 2 }
        );
        // Lower epoch → rollback refused.
        assert_eq!(
            install(&mut core, &snap(1, false)),
            InstallDisposition::RollbackRefused {
                current: 2,
                candidate: 1
            }
        );
        // Equal epoch, DIFFERENT bytes → refused (a change needs an epoch).
        assert_eq!(
            install(&mut core, &snap(2, true)),
            InstallDisposition::RollbackRefused {
                current: 2,
                candidate: 2
            }
        );
        // Byte-identical → the silent idempotent arm.
        assert_eq!(
            install(&mut core, &snap2),
            InstallDisposition::AlreadyCurrent { epoch: 2 }
        );
        // Strictly greater again → installs.
        assert_eq!(
            install(&mut core, &snap(3, false)),
            InstallDisposition::Installed { epoch: 3 }
        );
    }

    /// owed t13/92: a static coordinator that an installed snapshot removes
    /// stops shaping this seat's directory. A listing it sends afterwards (one
    /// already in flight at the install) adds no rows and derives no client,
    /// and the reconcile prunes its session entry and the slice it sent while
    /// a member. While it was a member, the same listing derived a client.
    #[tokio::test]
    async fn a_removed_static_coordinators_listing_adds_nothing_and_its_slice_is_pruned() {
        let sk = random_secret();
        let id_self = *sk.public().as_bytes();
        let (id_static, id_m) = (
            *random_secret().public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let snap = |epoch: u64, with_static: bool| {
            let mut members = vec![
                (id_self, "00000000-0000-4000-8000-00000000d5e1"),
                (id_m, "00000000-0000-4000-8000-0000000000d2"),
            ];
            if with_static {
                members.push((id_static, "00000000-0000-4000-8000-737461746963"));
            }
            snapshot_bytes(&root, epoch, &members, &[])
        };
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        core.static_coordinator_ids = [id_static].into_iter().collect();
        core.coord_shutdown = Some(CancellationToken::new());
        let listing = || Event::DirectoryListing {
            source: id_static,
            entries: vec![crate::coord::NodeAddr {
                endpoint_id: id_m.to_vec(),
                services: vec![crate::COORD_SERVICE.to_string()],
                relay_url: None,
                published_at_unix: 1,
            }],
        };

        assert!(
            core.try_install(&snap(1, true), SnapshotSource::File, now_unix())
                .installed()
        );
        core.on_event(Event::CoordinatorSession {
            id: id_static,
            connected: true,
        });
        core.on_event(listing());
        core.reconcile_coordinator_clients();
        assert!(
            core.directory.contains_key(&id_static),
            "a member's listing lands"
        );
        assert_eq!(
            core.coord_clients.keys().copied().collect::<Vec<_>>(),
            vec![id_m],
            "a member's listing derives a client"
        );

        assert!(
            core.try_install(&snap(2, false), SnapshotSource::File, now_unix())
                .installed()
        );
        core.reconcile_coordinator_clients();
        assert!(
            !core.directory.contains_key(&id_static),
            "the removed coordinator's slice is pruned"
        );
        assert!(
            !core.coordinator_sessions.contains(&id_static),
            "and its session entry"
        );
        assert!(
            core.coord_clients.is_empty(),
            "nothing derives from its rows"
        );

        // Asserted before the reconcile, whose prune would hide the rows.
        core.on_event(listing());
        assert!(
            !core.directory.contains_key(&id_static),
            "a listing from a removed coordinator adds no rows"
        );
        core.reconcile_coordinator_clients();
        assert!(core.coord_clients.is_empty(), "and derives no client");
    }

    /// Derived coordinator reconcile rules (byzantion/5.4): targets =
    /// membership ∩ directory-`coord` (client directory ∪ serving
    /// directory), never self, never a static coordinator id (static wins);
    /// a target that stops qualifying is cancelled.
    #[tokio::test]
    async fn derived_coordinator_reconcile_rules() {
        let sk = random_secret();
        let id_self = *sk.public().as_bytes();
        let (id_static, id_derived, id_stranger, id_srv) = (
            *random_secret().public().as_bytes(),
            *random_secret().public().as_bytes(),
            *random_secret().public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_static, "00000000-0000-4000-8000-737461746963"),
            (id_derived, "00000000-0000-4000-8000-646572697665"),
            (id_srv, "00000000-0000-4000-8000-737276000000"),
            // The listing source is a member: a listing only comes from one (t13/92).
            (TEST_COORD, "00000000-0000-4000-8000-0000000000c0"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        core.coord = Some(Arc::new(CoordServerState::new(
            root.root_public_sec1(),
            authorized.clone(),
            core.installed.clone(),
        )));
        core.static_coordinator_ids = [id_static].into_iter().collect();
        core.coord_shutdown = Some(CancellationToken::new());
        assert!(
            core.try_install(&snap1, SnapshotSource::File, now_unix())
                .installed()
        );

        let entry = |id: [u8; 32]| crate::coord::NodeAddr {
            endpoint_id: id.to_vec(),
            services: vec![crate::COORD_SERVICE.to_string()],
            relay_url: None,
            published_at_unix: 1,
        };
        // Client directory: self (excluded), the static coordinator
        // (excluded — static wins), a member (derived), a stranger whose
        // entry the advisory directory carries but membership refuses.
        core.on_event(Event::DirectoryListing {
            source: TEST_COORD,
            entries: vec![
                entry(id_self),
                entry(id_static),
                entry(id_derived),
                entry(id_stranger),
            ],
        });
        // Serving directory: a member that published TO this seat.
        core.coord
            .as_ref()
            .unwrap()
            .directory_publish(id_srv, entry(id_srv))
            .unwrap();

        core.reconcile_coordinator_clients();
        let mut active: Vec<MeshId> = core.coord_clients.keys().copied().collect();
        active.sort();
        let mut expected = vec![id_derived, id_srv];
        expected.sort();
        assert_eq!(active, expected, "membership ∩ coord, never self/static");

        // The derived target stops advertising: its client cancels; the
        // serving-directory one stays.
        core.on_event(Event::DirectoryListing {
            source: TEST_COORD,
            entries: vec![],
        });
        core.reconcile_coordinator_clients();
        let token = core.coord_clients.get(&id_srv).cloned();
        assert_eq!(
            core.coord_clients.keys().copied().collect::<Vec<_>>(),
            vec![id_srv]
        );
        assert!(token.is_some_and(|t| !t.is_cancelled()));
    }

    // ---- byzantion/6.1: the mesh-status read (tag 98) ----

    /// The tag-98 wire vocabularies are append-only from birth and mirror
    /// the supervisor's sets exactly (the 6.1 wire rider): presence states,
    /// `GoneReason` strings (the Display impls ARE the wire strings — one
    /// vocabulary, no second mapping), path kinds. Every match is
    /// exhaustive — a new variant extends the table here or fails to
    /// compile, never drifts silently.
    #[test]
    fn mesh_status_wire_vocabularies_mirror_presence_and_path_sets() {
        use crate::presence::GoneReason;

        for (state, wire) in [
            (PeerPresence::Up, "up"),
            (PeerPresence::Degraded, "degraded"),
            (PeerPresence::Gone, "gone"),
        ] {
            match state {
                PeerPresence::Up | PeerPresence::Degraded | PeerPresence::Gone => {}
            }
            assert_eq!(state.to_string(), wire);
        }

        let reasons: Vec<(GoneReason, &str)> = vec![
            (GoneReason::Revoked, "revoked"),
            (GoneReason::RelayDeauthorized, "relay_deauthorized"),
            (GoneReason::KeepaliveTimeout, "keepalive_timeout"),
            (
                GoneReason::PeerClosed {
                    code: 7,
                    reason: "bye".to_string(),
                },
                "peer_closed(code=7, reason=\"bye\")",
            ),
            (GoneReason::GrantRevoked, "grant_revoked"),
            (
                GoneReason::Keyless {
                    end: KeylessEnd::Peer,
                },
                "keyless(peer)",
            ),
            (
                GoneReason::Keyless {
                    end: KeylessEnd::Local,
                },
                "keyless(local)",
            ),
            (GoneReason::LocalShutdown, "local_shutdown"),
            (
                GoneReason::TransportError("boom".to_string()),
                "transport_error(\"boom\")",
            ),
        ];
        for (reason, wire) in &reasons {
            match reason {
                GoneReason::Revoked
                | GoneReason::Keyless { .. }
                | GoneReason::RelayDeauthorized
                | GoneReason::GrantRevoked
                | GoneReason::KeepaliveTimeout
                | GoneReason::PeerClosed { .. }
                | GoneReason::LocalShutdown
                | GoneReason::TransportError(_) => {}
            }
            assert_eq!(&reason.to_string(), wire);
        }

        for (kind, wire) in [
            (PathKind::Direct, "direct"),
            (PathKind::Relay, "relay"),
            (PathKind::Mixed, "mixed"),
            (PathKind::Unknown, "unknown"),
        ] {
            assert_eq!(path_kind_str(kind), wire);
        }
    }

    /// Report fidelity, deterministically through the REAL install gate
    /// (byzantion/6.1): members render verbatim from the installed
    /// artifact's cert payloads (self included — the 6.4 compose baseline),
    /// the relay block mirrors the ceiling + selection, the epoch is the
    /// installed epoch, a never-connected member reads `gone` with empty
    /// reason/transition, and the coordinator block renders the seat's own
    /// client targets with session connectedness.
    #[tokio::test]
    async fn mesh_status_renders_members_relays_epoch_and_coordinator() {
        let sk = random_secret();
        let id_self = *sk.public().as_bytes();
        let id_b = *random_secret().public().as_bytes();
        let root = MeshRoot::generate();

        // Custom payloads: a finite expiry + a capability key, so the wire
        // rendering (RFC 3339, bytes passthrough) is assertable. The key is a
        // REAL prime-order point: the cert plane refuses anything else at mint
        // and at verify, so a filler pattern is no longer a representable slot.
        let capability = CapabilityKey::from_seed(&[0x04; 32])
            .public_bytes()
            .to_vec();
        let mut pay_self = member_payload(id_self, "00000000-0000-4000-8000-00000000d5e1");
        pay_self.user_id = "operator".to_string();
        // Inside the member-cert ceiling at the real clock the gate installs at.
        let not_after = now_unix() + 30 * 86_400;
        pay_self.not_after_unix = not_after;
        pay_self.capability_pubkey = capability.clone();
        let mut pay_b = member_payload(id_b, "00000000-0000-4000-8000-0000000000db");
        pay_b.not_after_unix = not_after;
        let certs = vec![root.mint(pay_self).unwrap(), root.mint(pay_b).unwrap()];
        let entries = vec![
            proxenos_mesh_cert::RelayEntry {
                name: "fsn1".to_string(),
                url: "https://fsn1.relay.example".to_string(),
                roles: 0, // force-stamped by mint
                region: "eu-fsn1".to_string(),
            },
            proxenos_mesh_cert::RelayEntry {
                name: "hel1".to_string(),
                url: "https://hel1.relay.example".to_string(),
                roles: 0,
                region: String::new(),
            },
        ];
        let snap = root
            .sign_snapshot_with_relays(1, &certs, &[], &entries)
            .unwrap()
            .encode_to_vec();

        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized,
            root.root_public_sec1(),
            id_self,
            None,
        );
        core.relay_selection = Some(vec!["fsn1".to_string()]);

        // Pre-install: the bootstrap window — epoch 0, no members, ceiling
        // inactive, self unresolvable in the (empty) set.
        let empty = core.mesh_status();
        assert!(empty.enabled);
        assert_eq!(empty.installed_epoch, 0);
        assert!(empty.members.is_empty() && empty.peers.is_empty());
        let r = empty.relays.unwrap();
        assert!(r.bootstrap_active && !r.staged_rebind);
        assert!(r.authorized.is_empty() && r.effective.is_empty());
        assert_eq!(empty.device_uuid, "");
        assert_eq!(empty.endpoint_id, id_self.to_vec());

        // Install through the ONE gate.
        core.on_tick(Some(snap.clone()), now_unix());
        let s = core.mesh_status();

        assert!(s.enabled);
        assert_eq!(s.device_uuid, "00000000-0000-4000-8000-00000000d5e1");
        assert_eq!(s.endpoint_id, id_self.to_vec());
        assert_eq!(s.installed_epoch, 1);

        assert_eq!(s.members.len(), 2);
        let m_self = s
            .members
            .iter()
            .find(|m| m.device_uuid == "00000000-0000-4000-8000-00000000d5e1")
            .unwrap();
        assert_eq!(m_self.endpoint_id, id_self.to_vec());
        assert_eq!(m_self.user_id, "operator");
        assert_eq!(m_self.capability_pubkey, capability);
        // An independent oracle, not `rfc3339_unix` itself: the wire string
        // is UTC `Z` and parses back to the cert's exact second.
        assert!(m_self.not_after.ends_with('Z'), "{}", m_self.not_after);
        let parsed = time::OffsetDateTime::parse(
            &m_self.not_after,
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap_or_else(|e| panic!("{}: {e}", m_self.not_after));
        assert_eq!(parsed.unix_timestamp(), not_after as i64);
        assert!(
            s.members
                .iter()
                .any(|m| m.device_uuid == "00000000-0000-4000-8000-0000000000db")
        );

        // Relays: the full authorized ceiling; selection echoed with the
        // explicit present marker; effective = authorized ∩ selected; epoch
        // 1 ends the bootstrap window; unbound relay transport + a nonempty
        // effective set = the staged 0→n floor.
        let r = s.relays.unwrap();
        assert_eq!(r.authorized.len(), 2);
        let fsn1 = r.authorized.iter().find(|a| a.name == "fsn1").unwrap();
        assert_eq!(fsn1.url, "https://fsn1.relay.example");
        assert_eq!(fsn1.region, "eu-fsn1");
        assert_ne!(fsn1.roles, 0, "roles force-stamped by mint");
        assert!(r.selection_present);
        assert_eq!(r.selection, vec!["fsn1".to_string()]);
        assert_eq!(r.effective.len(), 1);
        assert_eq!(r.effective[0].name, "fsn1");
        assert!(!r.bootstrap_active);
        assert!(r.staged_rebind, "effective nonempty, transport unbound");
        // byzantion/10.5a: an UNSAMPLED relay reports the all-default shape —
        // byte-identical to what an old writer sends. "No health known" must
        // never render as gated.
        assert!(!r.effective[0].gated);
        assert!(r.effective[0].gate_reason.is_empty());
        assert_eq!(r.effective[0].tier, 0);
        assert!(r.effective[0].tier_expiry.is_empty());

        // Peers: the one NON-SELF member; no connection history = gone with
        // empty reason/transition — never an error.
        assert_eq!(s.peers.len(), 1);
        let p = &s.peers[0];
        assert_eq!(p.device_uuid, "00000000-0000-4000-8000-0000000000db");
        assert_eq!(p.presence, "gone");
        assert!(p.gone_reason.is_empty() && p.last_transition_at.is_empty());
        assert!(p.path_kind.is_empty() && p.relay_url.is_empty());
        assert_eq!(p.rtt_ms, 0);

        // Coordinator: not serving (det_core); a static target renders with
        // its origin, `connected` tracking the session edges.
        let id_c = *random_secret().public().as_bytes();
        core.static_coordinator_ids.insert(id_c);
        core.on_event(Event::CoordinatorSession {
            id: id_c,
            connected: true,
        });
        let c = core.mesh_status().coordinator.unwrap();
        assert!(!c.serving);
        assert_eq!(c.served_epoch, 1);
        assert_eq!(c.connections.len(), 1);
        assert_eq!(c.connections[0].endpoint_id, id_c.to_vec());
        assert_eq!(c.connections[0].origin, "static");
        assert!(c.connections[0].connected);
        core.on_event(Event::CoordinatorSession {
            id: id_c,
            connected: false,
        });
        let c = core.mesh_status().coordinator.unwrap();
        assert!(!c.connections[0].connected);
    }

    /// byzantion/10.5a: the four-field tail-append reaches the wire from the
    /// RAM-only fold, and an OLD WRITER decodes as "no health known".
    ///
    /// LINK 2 of the three-link wire→pane chain. The injected reason here is
    /// live-captured by link 1 — `proxenos-agora`'s
    /// `local_twin::typed_reason_prefix_stable` proves a real gated relay +
    /// iroh's wrapping render exactly this grammar to `home_relay_status()`
    /// — and link 3 is `app/src-tauri/src/fleet.rs`'s
    /// `the_deny_class_matrix_separates_billing_from_everything_else`, which
    /// takes this message's `gated`/`gate_reason` to the pane's classes. A
    /// live twin cannot reach this fold (its plain-HTTP relay is
    /// unrepresentable in a signed ceiling), so the chain is these three
    /// tests sharing the frozen deny grammar — keep the citations in sync.
    ///
    /// The old-writer arm is the one that matters for compatibility: a
    /// pre-10.5a daemon emits a two-field message, so the four new fields
    /// arrive at their proto3 defaults. Those defaults must read as absence,
    /// never as a claim — `gated = false` on a relay nobody sampled, not
    /// `gated` because the field was missing.
    #[tokio::test]
    async fn relay_health_reaches_the_wire_and_an_old_writer_decodes_as_unknown() {
        use prost::Message as _;
        use proxenos_proto::ipc as proto;

        let sk = random_secret();
        let id_self = *sk.public().as_bytes();
        let root = MeshRoot::generate();
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized.clone(),
            root.root_public_sec1(),
            id_self,
            None,
        );
        core.managed_suffixes = vec!["relay.proxenos.test".to_string()];
        let snap = snapshot_bytes_with_relays(
            &root,
            1,
            &[(id_self, "00000000-0000-4000-8000-00000000d5e1")],
            &[("fsn1", "https://fsn1.relay.proxenos.test")],
        );
        assert!(matches!(
            core.try_install(&snap, SnapshotSource::File, now_unix()),
            InstallDisposition::Installed { epoch: 1 }
        ));

        let url: RelayUrl = "https://fsn1.relay.proxenos.test".parse().unwrap();
        core.sample_relay_health(
            vec![(
                url,
                false,
                Some("The relay denied our authentication (entitlement: voucher expired)".into()),
            )],
            1_000,
        );

        let relays = core.mesh_status().relays.unwrap();
        assert!(
            relays.bootstrap.is_empty(),
            "an ACTIVE ceiling renders no bootstrap rows — the two lists are \
             mutually exclusive by construction"
        );
        let effective = relays.effective;
        assert_eq!(effective.len(), 1);
        assert!(effective[0].gated);
        assert_eq!(effective[0].gate_reason, "entitlement: voucher expired");
        // No voucher is cached in this core, so the tier half stays absent
        // even though the relay IS managed — the badge reports what the seat
        // holds, not what it wishes it held.
        assert_eq!(effective[0].tier, 0);
        assert!(effective[0].tier_expiry.is_empty());

        // The old-writer shape: only fields 1-2 on the wire.
        let old_writer = proto::MeshRelayEffectiveProto {
            name: "fsn1".into(),
            url: "https://fsn1.relay.proxenos.test".into(),
            ..Default::default()
        };
        let mut bytes = Vec::new();
        old_writer.encode(&mut bytes).unwrap();
        let decoded = proto::MeshRelayEffectiveProto::decode(bytes.as_slice()).unwrap();
        assert_eq!(decoded.name, "fsn1");
        assert!(
            !decoded.gated,
            "an absent field is 'no health known', never a gate claim"
        );
        assert!(decoded.gate_reason.is_empty());
        assert_eq!(decoded.tier, 0);
        assert!(decoded.tier_expiry.is_empty());
    }

    /// byzantion/10.5a as-built: at installed epoch 0 the tag-98 reply
    /// carries the seat's config relays as BOOTSTRAP rows — the separate
    /// list, never folded into `effective` (whose rows stay signed-derived
    /// by construction). This is what puts the subscribe banner in front of
    /// the activation-moment operator; live-asserted end-to-end by the agora
    /// twin's `bootstrap_gate_reaches_the_wire_live`.
    #[tokio::test]
    async fn bootstrap_relays_reach_the_wire_as_their_own_list() {
        let root = MeshRoot::generate();
        let managed: RelayUrl = "https://fsn1.relay.proxenos.test".parse().unwrap();
        let dir = custody_tempdir();
        let paths = Paths {
            root_pub: dir.path().join("root-pub.sec1"),
            snapshot: dir.path().join("absent.bin"),
            key: dir.path().join("mesh/transport.key"),
        };
        std::fs::write(&paths.root_pub, root.root_public_sec1()).unwrap();
        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.relay_urls = vec![managed.to_string()];
        cfg.managed_relay_suffixes = vec!["relay.proxenos.test".to_string()];
        let (_tap, mut sup) = start_tapped(cfg).await;

        // Before any sample: the row exists (the seat IS homed on it) with
        // no health known — the same absence shape as an unsampled
        // effective row.
        let relays = sup.core.mesh_status().relays.unwrap();
        assert!(relays.bootstrap_active);
        assert!(
            relays.effective.is_empty(),
            "epoch 0 has no ceiling — nothing may render as signed-derived"
        );
        assert_eq!(relays.bootstrap.len(), 1);
        assert_eq!(relays.bootstrap[0].url, managed.to_string());
        assert!(!relays.bootstrap[0].gated);
        assert!(relays.bootstrap[0].gate_reason.is_empty());

        // A typed deny lands: the fold reaches the bootstrap row exactly as
        // it reaches an effective row.
        sup.core.sample_relay_health(
            vec![(
                managed.clone(),
                false,
                Some(
                    "connection failed (The relay denied our authentication \
                     (entitlement: missing voucher))"
                        .into(),
                ),
            )],
            1_000,
        );
        let relays = sup.core.mesh_status().relays.unwrap();
        assert!(relays.bootstrap[0].gated);
        assert_eq!(
            relays.bootstrap[0].gate_reason,
            "entitlement: missing voucher"
        );
    }

    /// The staged_rebind truth table + the selection present/absent marker
    /// (byzantion/6.1): staged = ceiling active ∧ effective nonempty ∧
    /// relay transport unbound (the 0→n rebind floor); bootstrap_active =
    /// epoch 0; `selection_present` distinguishes the absent key
    /// (all-authorized) from the explicit empty opt-out.
    #[tokio::test]
    async fn mesh_status_selection_marker_and_staged_rebind_truth_table() {
        let sk = random_secret();
        let id_self = *sk.public().as_bytes();
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let root = MeshRoot::generate();
        let mut core = det_core(
            transport,
            authorized,
            root.root_public_sec1(),
            id_self,
            None,
        );

        // The selection marker: absent ≠ empty.
        assert!(!core.mesh_status().relays.unwrap().selection_present);
        core.relay_selection = Some(vec![]);
        let r = core.mesh_status().relays.unwrap();
        assert!(r.selection_present && r.selection.is_empty());
        core.relay_selection = Some(vec!["fsn1".to_string()]);
        assert_eq!(core.mesh_status().relays.unwrap().selection, ["fsn1"]);

        let effective_one = effective_relays(
            &[proxenos_mesh_cert::RelayEntry {
                name: "fsn1".to_string(),
                url: "https://fsn1.relay.example".to_string(),
                roles: proxenos_mesh_cert::RELAY_ROLE_RELAY,
                region: String::new(),
            }],
            None,
        );
        for (epoch, effective, bound, want_bootstrap, want_staged) in [
            (0u64, vec![], false, true, false), // the bootstrap window
            (1, vec![], false, false, false),   // the signed LAN-only posture
            (1, effective_one.clone(), false, false, true), // the 0→n floor
            (1, effective_one.clone(), true, false, false), // bound: applied
        ] {
            *core.ceiling.write().unwrap() = RelayCeiling {
                epoch,
                effective,
                bootstrap_self: None,
            };
            core.relay_transport_bound = bound;
            let r = core.mesh_status().relays.unwrap();
            assert_eq!(
                (r.bootstrap_active, r.staged_rebind),
                (want_bootstrap, want_staged),
                "epoch={epoch} bound={bound}"
            );
        }
    }

    /// Last-transition stamping under a scripted machine (byzantion/6.1):
    /// the record stamps on every fold move (register → up, misses →
    /// degraded → gone), timestamps parse RFC 3339 and never regress, and
    /// the gone reason appears exactly at the gone fold.
    #[tokio::test]
    async fn mesh_status_last_transition_is_monotonic_under_a_scripted_machine() {
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, "00000000-0000-4000-8000-0000000000dd"),
        ];
        let snap = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(set_from(&snap, &root.root_public_sec1())));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap()
            .0,
        );
        let mut core = det_core(
            transport,
            authorized,
            root.root_public_sec1(),
            id_self,
            None,
        );
        // The report keys members off the INSTALLED artifact; peers come
        // from the set — install through the gate so both agree.
        core.on_tick(Some(snap.clone()), now_unix());

        let parse = |s: &str| {
            time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339)
                .unwrap_or_else(|e| panic!("un-parseable last_transition_at {s:?}: {e}"))
        };
        let peer_row = |core: &SupervisorCore| {
            core.mesh_status()
                .peers
                .iter()
                .find(|p| p.device_uuid == "00000000-0000-4000-8000-0000000000dd")
                .cloned()
                .expect("dev-d renders")
        };

        // Register → up (stamped).
        core.register_stub(Arc::new(StubConn::new(id_d)), Direction::TheyDialed);
        let up = peer_row(&core);
        assert_eq!(up.presence, "up");
        assert!(up.gone_reason.is_empty());
        let t_up = parse(&up.last_transition_at);

        // inert_keepalive thresholds: degraded at 2 misses, gone at 4 — WE
        // drive the machine; no timer fires in this test.
        let key = ConnKey { peer: id_d, id: 1 };
        core.on_event(Event::MissedPing { key });
        assert_eq!(peer_row(&core).presence, "up", "one miss is not degraded");
        core.on_event(Event::MissedPing { key });
        let degraded = peer_row(&core);
        assert_eq!(degraded.presence, "degraded");
        assert!(
            degraded.gone_reason.is_empty(),
            "degraded carries no gone reason"
        );
        let t_degraded = parse(&degraded.last_transition_at);
        assert!(t_degraded >= t_up);

        core.on_event(Event::MissedPing { key });
        core.on_event(Event::MissedPing { key });
        let gone = peer_row(&core);
        assert_eq!(gone.presence, "gone");
        assert_eq!(gone.gone_reason, "keepalive_timeout");
        let t_gone = parse(&gone.last_transition_at);
        assert!(t_gone >= t_degraded);
        assert_eq!(gone.rtt_ms, 0, "no live connection");
    }

    /// The live arm (byzantion/6.1 — the m65 offline-demo mechanics under
    /// tuned keepalive, software certs, `AllowDevSoftware`): a live peer
    /// reads `up` with a direct path; the peer wedging (alive transport,
    /// silent application — the timeout detection path for a killed peer)
    /// drives degraded → gone(keepalive_timeout) within the configured
    /// bounds, with the last-transition timestamp advancing and the last
    /// path RETAINED past the connection's removal.
    #[tokio::test]
    async fn mesh_status_live_peer_up_with_path_then_gone_with_advancing_timestamps() {
        let dir = custody_tempdir();
        let key_path = dir.path().join("mesh/transport.key");
        let id_a = load_or_create_transport_key(&key_path)
            .unwrap()
            .endpoint_id();
        let sk_p = random_secret();
        let id_p = *sk_p.public().as_bytes();
        let root = MeshRoot::generate();
        let members = [
            (id_a, "00000000-0000-4000-8000-0000000000da"),
            (id_p, "00000000-0000-4000-8000-0000000000d3"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let paths = write_paths(dir.path(), &root, &snap1);

        // p accepts and holds the connection but never speaks keepalive
        // (the wedged peer — the keepalive-timeout test's idiom; the
        // reporter drives p's accept/handshake side).
        let peer_set = Arc::new(RwLock::new(set_from(&snap1, &root.root_public_sec1())));
        let p = Arc::new(
            IrohTransport::bind_local(
                sk_p,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(peer_set),
            )
            .await
            .unwrap()
            .0,
        );
        let _p_causes = spawn_close_reporter(p.clone());

        // Tuned keepalive with WIDE windows (degraded ≈ 200 ms, gone ≈
        // 1.5 s) so the up and degraded states are readable without racing
        // the machine.
        let cfg = config(
            &paths,
            KeepaliveConfig {
                interval: Duration::from_millis(50),
                degraded_misses: 4,
                gone_misses: 30,
            },
            vec![StaticPeer {
                id: id_p,
                relay_url: None,
                hints: p.bound_sockets(),
            }],
        );
        let (mut tap, sup) = start_tapped(cfg).await;
        let status = sup.mesh_status_client();
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));

        await_tap(
            &mut tap,
            "presence up",
            |e| matches!(e, TapEvent::Presence { peer, to, .. } if *peer == id_p && to == "up"),
        )
        .await;
        let parse = |s: &str| {
            time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339)
                .unwrap_or_else(|e| panic!("un-parseable timestamp {s:?}: {e}"))
        };
        let row = |s: &proxenos_proto::ipc::QueryMeshStatusResponse| {
            s.peers
                .iter()
                .find(|p| p.device_uuid == "00000000-0000-4000-8000-0000000000d3")
                .cloned()
                .expect("dev-p renders")
        };

        // Up, with the identity/epoch context.
        let s = status.status().await.unwrap();
        assert!(s.enabled);
        assert_eq!(s.device_uuid, "00000000-0000-4000-8000-0000000000da");
        assert_eq!(s.installed_epoch, 1);
        assert_eq!(s.members.len(), 2);
        let up = row(&s);
        assert_eq!(up.presence, "up");
        let t_up = parse(&up.last_transition_at);

        // Once a path_report tick has sampled: a direct loopback path.
        let up = tokio::time::timeout(PATIENCE, async {
            loop {
                let r = row(&status.status().await.unwrap());
                if !r.path_kind.is_empty() {
                    return r;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("a path_report tick samples the path");
        assert_eq!(up.path_kind, "direct", "loopback reads direct");

        // Degraded (the wide window makes the read deterministic).
        await_tap(&mut tap, "presence degraded", |e| {
            matches!(e, TapEvent::Presence { peer, to, .. } if *peer == id_p && to == "degraded")
        })
        .await;
        let degraded = row(&status.status().await.unwrap());
        assert_eq!(degraded.presence, "degraded");
        let t_degraded = parse(&degraded.last_transition_at);
        assert!(t_degraded >= t_up);

        // Gone(keepalive_timeout) within the configured bounds; the reason,
        // the advancing timestamp, and the RETAINED last path all render
        // after the connection left the registry.
        await_tap(&mut tap, "presence gone(keepalive_timeout)", |e| {
            matches!(
                e,
                TapEvent::Presence { peer, to, reason, .. }
                    if *peer == id_p && to == "gone" && reason == "keepalive_timeout"
            )
        })
        .await;
        let gone = row(&status.status().await.unwrap());
        assert_eq!(gone.presence, "gone");
        assert_eq!(gone.gone_reason, "keepalive_timeout");
        let t_gone = parse(&gone.last_transition_at);
        assert!(t_gone > t_up, "the transition timestamp advanced");
        assert!(t_gone >= t_degraded);
        assert_eq!(gone.path_kind, "direct", "last path survives removal");
        assert_eq!(gone.rtt_ms, 0, "no live connection");

        token.cancel();
        run.await.unwrap();
    }

    /// `serve_coordinator = true` flips the report's serving flag and the
    /// served epoch reads the installed epoch (ONE state, ADR 0020); a
    /// static coordinator target renders with its origin. The report's view
    /// is the serving seat's OWN — the schema carries no fetcher-shaped
    /// field (the ZDR line).
    #[tokio::test]
    async fn mesh_status_serving_flag_and_static_coordinator_target() {
        let dir = custody_tempdir();
        let root = MeshRoot::generate();
        let key_path = dir.path().join("mesh/transport.key");
        let id_a = load_or_create_transport_key(&key_path)
            .unwrap()
            .endpoint_id();
        let id_c = *random_secret().public().as_bytes();
        let members = [
            (id_a, "00000000-0000-4000-8000-0000000000da"),
            (id_c, "00000000-0000-4000-8000-0000000000dc"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let paths = write_paths(dir.path(), &root, &snap1);

        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.serve_coordinator = true;
        cfg.coordinators = vec![CoordinatorPeer {
            id: id_c,
            relay_url: None,
            hints: vec![],
        }];
        let (_tap, sup) = start_tapped(cfg).await;
        let status = sup.mesh_status_client();
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));

        let s = status.status().await.unwrap();
        let c = s.coordinator.expect("coordinator block always renders");
        assert!(c.serving, "serve_coordinator flips the flag");
        assert_eq!(c.served_epoch, 1, "ONE state: the installed epoch");
        assert_eq!(c.connections.len(), 1);
        assert_eq!(c.connections[0].endpoint_id, id_c.to_vec());
        assert_eq!(c.connections[0].origin, "static");
        assert!(
            !c.connections[0].connected,
            "no coordinator answers at id_c"
        );

        token.cancel();
        run.await.unwrap();
    }

    // ---- Astra review A8-02: the trust chain read in custody ----

    /// `supervisor.rs` with every `//` line dropped: the scrapes below match
    /// code, never a comment.
    fn supervisor_code() -> String {
        include_str!("supervisor.rs")
            .replace("\r\n", "\n")
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .map(|line| format!("{line}\n"))
            .collect()
    }

    /// The production half of this file (before its test module).
    fn production_code() -> String {
        let code = supervisor_code();
        let anchor = concat!("#[cfg(test)]\n", "mod tests {\n");
        code.split_once(anchor)
            .expect("the test module")
            .0
            .to_string()
    }

    /// Every read of the trust chain in production goes through the custody
    /// reader: the root, the boot snapshot and the kept list in `start`, the
    /// snapshot at each tick; no plain `fs::read` remains to bypass it.
    #[test]
    fn the_supervisor_reads_the_trust_chain_only_through_the_custody_reader() {
        let code = production_code();
        let reader = concat!("proxenos_ipc::read_trusted_file", "_and_dir(");
        assert_eq!(code.matches(reader).count(), 1, "the tick");
        let boot = concat!("proxenos_ipc::read_trusted_file", "_and_dir_at_boot(");
        assert_eq!(
            code.matches(boot).count(),
            3,
            "the root, the snapshot and the kept list, retried"
        );
        assert!(!code.contains("fs::read("), "no plain read remains");
        // Whitespace-blind: rustfmt decides where the `let` wraps.
        let squashed = code.split_whitespace().collect::<Vec<_>>().join(" ");
        let root = concat!(
            "let root_pub = proxenos_ipc::read_trusted_file",
            "_and_dir_at_boot(&cfg.root_pub_path) .await .map_err("
        );
        assert_eq!(squashed.matches(root).count(), 1, "the root read, retried");
    }

    /// The boot snapshot read (Astra pre-check and delta): read through the
    /// bounded sharing retry, then only `NotFound` is "no snapshot yet";
    /// every other failure, a custody refusal and a hold past the bound
    /// included, refuses the start. Three arms, none waving a failure
    /// through.
    #[test]
    fn only_an_absent_boot_snapshot_is_none_yet_and_any_other_failure_refuses_the_start() {
        // Whitespace-blind: rustfmt decides where the `let` and the `match`
        // wrap.
        let code = production_code()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let anchor = concat!(
            "let boot_bytes = match proxenos_ipc::read_trusted_file",
            "_and_dir_at_boot(&cfg.snapshot_path).await {"
        );
        assert_eq!(code.matches(anchor).count(), 1, "the retried boot read");
        let body = code
            .split_once(anchor)
            .unwrap()
            .1
            .split_once("};")
            .expect("the boot read is unclosed")
            .0;
        let at = |needle: &str| {
            body.find(needle)
                .unwrap_or_else(|| panic!("the boot read lacks `{needle}`: {body}"))
        };
        let ok = at("Ok(bytes) => Some(bytes),");
        let absent = at(concat!(
            "Err(e) if e.kind() == std::io::ErrorKind::",
            "NotFound => None,"
        ));
        let refused = at("Err(e) => {");
        let start_refused = at("return Err(MeshStartError::Snapshot {");
        assert!(ok < absent && absent < refused && refused < start_refused);
        assert_eq!(body.matches("=>").count(), 3, "exactly three arms: {body}");
        assert!(
            !body.contains("Err(_)"),
            "no failure is waved through: {body}"
        );
    }

    /// The tick read: the custody reader off the async thread, the latch,
    /// the WARN on a refusal, then the tick, in that order.
    #[test]
    fn the_snapshot_tick_reads_in_custody_and_warns_through_the_latch() {
        let code = production_code();
        let anchor = concat!("_ = ticker.tick() => ", "{\n");
        assert_eq!(code.matches(anchor).count(), 1, "one snapshot tick arm");
        let body = code
            .split_once(anchor)
            .unwrap()
            .1
            .split_once("\n                }\n")
            .expect("the tick arm is unclosed")
            .0;
        let at = |needle: &str| {
            body.find(needle)
                .unwrap_or_else(|| panic!("the tick lacks `{needle}`: {body}"))
        };
        let read = at(concat!(
            "proxenos_ipc::read_trusted_file",
            "_and_dir(&path)"
        ));
        let gated = at(".filter(|e| proxenos_ipc::custody_refusal(e).is_some())");
        let stamped = at(concat!("proxenos_ipc::file", "_stamp(&path)"));
        assert!(
            read < gated && gated < stamped,
            "a stamp only for a refusal"
        );
        let judged = at("let (bytes, refused) = refusals.judge(read, stamp);");
        assert!(
            read < stamped && stamped < judged,
            "the stamp is taken off the async thread"
        );
        let warned = at("if let Some(refusal) = refused {");
        let warn = at("tracing::warn!(");
        let tick = at("core.on_tick(bytes, now_unix());");
        assert!(read < judged && judged < warned && warned < warn && warn < tick);
        assert!(
            code.contains("let mut refusals = proxenos_ipc::RefusalLatch::default();"),
            "one latch for the loop's life, not one per tick"
        );
    }

    /// Astra review A8-02 and the operational review: a snapshot file the
    /// custody check refuses at a tick leaves the seat exactly as a corrupt
    /// one does — the installed epoch and set kept (keep last-good), every
    /// member still admitted. The refused bytes never reach the gate (the
    /// read gives none); the corrupt ones reach it and are rejected. So a
    /// refused delivery that would have revoked `id_d` leaves it a member
    /// until the file is fixed; the WARN says so, once.
    #[tokio::test]
    async fn a_refused_snapshot_at_a_tick_keeps_the_installed_set_as_a_corrupt_one_does() {
        let root = MeshRoot::generate();
        let sk = random_secret();
        let (id_self, id_d) = (
            *sk.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let d_uuid = "00000000-0000-4000-8000-0000000000dd";
        let members = [
            (id_self, "00000000-0000-4000-8000-00000000d5e1"),
            (id_d, d_uuid),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let path = std::path::Path::new("mesh/snapshot.bin");
        let refusal = || {
            std::io::Error::from(proxenos_ipc::CustodyRefusal {
                path: path.to_path_buf(),
                found: "its DACL grants BUILTIN\\Administrators (S-1-5-32-544)".to_string(),
                account: "S-1-5-21-1-2-3-1000".to_string(),
            })
        };
        let mut outcomes = Vec::new();
        for refused in [false, true] {
            let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
            let transport = Arc::new(
                IrohTransport::bind_local(
                    random_secret(),
                    vec![PRESENCE_ALPN.to_vec()],
                    AdmissionHook::new(authorized.clone()),
                )
                .await
                .unwrap()
                .0,
            );
            let mut core = det_core(
                transport,
                authorized.clone(),
                root.root_public_sec1(),
                id_self,
                None,
            );
            core.on_tick(Some(snap1.clone()), now_unix());
            assert_eq!(
                authorized.read().unwrap().epoch(),
                1,
                "INSTRUMENT: the base install"
            );
            if refused {
                let mut latch = proxenos_ipc::RefusalLatch::default();
                let (bytes, warn) = latch.judge(Err(refusal()), None);
                assert!(warn.is_some(), "the refusal WARNs");
                assert_eq!(bytes, None, "no bytes reach the gate");
                core.on_tick(bytes, now_unix());
                // The next tick finds the same refused file: no bytes, quiet.
                let (bytes, warn) = latch.judge(Err(refusal()), None);
                assert!(warn.is_none() && bytes.is_none());
                core.on_tick(bytes, now_unix());
            } else {
                core.on_tick(Some(b"not a snapshot".to_vec()), now_unix());
            }
            let set = authorized.read().unwrap();
            outcomes.push((set.epoch(), set.contains(&id_d), set.len()));
        }
        assert_eq!(outcomes[0], (1, true, 2), "the corrupt file kept the set");
        assert_eq!(
            outcomes[1], outcomes[0],
            "the refused file: the same outcome"
        );
    }

    /// Astra review A8-02, the Windows glue: a root, snapshot or kept file that
    /// grants another principal, or a directory holding them that does,
    /// refuses the start, naming the object. In custody, the same layout
    /// starts.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_root_snapshot_or_mesh_dir_granting_another_principal_refuses_the_start() {
        fn icacls(path: &Path, args: &[&str]) {
            let status = std::process::Command::new("icacls")
                .arg(path)
                .args(args)
                .stdout(std::process::Stdio::null())
                .status()
                .expect("INSTRUMENT: icacls runs");
            assert!(status.success(), "INSTRUMENT: icacls {args:?}");
        }
        let root = MeshRoot::generate();
        let snap = snapshot_bytes(
            &root,
            1,
            &[(
                *random_secret().public().as_bytes(),
                "00000000-0000-4000-8000-00000000d5e1",
            )],
            &[],
        );
        // (case, the file given Everyone's entry or the directory, whose
        // refusal it is)
        for (case, target, refuses) in [
            ("the root", Some("root-pub.sec1"), "root"),
            ("the snapshot", Some("snapshot.bin"), "snapshot"),
            ("the kept list", Some("snapshot.kept.bin"), "kept"),
            ("the directory holding them", None, "root"),
        ] {
            let tmp = custody_tempdir();
            let dir = tmp.path().join("mesh");
            std::fs::create_dir(&dir).unwrap();
            let paths = write_paths(&dir, &root, &snap);
            std::fs::write(dir.join("snapshot.kept.bin"), &snap).unwrap();
            let cfg = || {
                let mut cfg = config(&paths, inert_keepalive(), vec![]);
                cfg.kept_list = Some(KeptList {
                    path: dir.join("snapshot.kept.bin"),
                    installs: watch::channel(None).0,
                });
                cfg
            };
            let granted = target.map_or_else(|| dir.clone(), |name| dir.join(name));
            icacls(&granted, &["/grant", "*S-1-1-0:(W)"]);
            let refusal = match MeshSupervisor::start(cfg()).await {
                Err(MeshStartError::RootPub { source, .. }) if refuses == "root" => source,
                Err(MeshStartError::Snapshot { source, .. }) if refuses == "snapshot" => source,
                Err(MeshStartError::KeptList { source, .. }) if refuses == "kept" => source,
                Err(other) => panic!("{case}: {other}"),
                Ok(_) => panic!("{case}: started"),
            };
            let refusal = proxenos_ipc::custody_refusal(&refusal)
                .unwrap_or_else(|| panic!("{case}: not a custody refusal: {refusal}"));
            assert_eq!(refusal.path, granted, "{case}");
            assert!(
                refusal.found.ends_with(" (S-1-1-0)"),
                "{case}: {}",
                refusal.found
            );
            icacls(&granted, &["/remove:g", "*S-1-1-0"]);
            let sup = MeshSupervisor::start(cfg())
                .await
                .unwrap_or_else(|e| panic!("{case}: in custody it starts: {e}"));
            drop(sup);
        }
    }

    mod source_arbitration_proptest {
        use super::*;
        use proptest::prelude::*;
        use std::collections::HashMap as StdHashMap;
        use std::sync::OnceLock;

        /// Root pub + pre-signed snapshots per (epoch, revoke) + a shared
        /// transport (bound once on a leaked runtime — the core's step
        /// methods are sync; only the bind needs tokio). One signing pass
        /// for the whole run: RFC 6979 signing is deterministic but
        /// expensive, AND the determinism is load-bearing for the
        /// classification proptest (equal (epoch, revoke) pairs are
        /// byte-identical — the AlreadyCurrent arm).
        struct Corpus {
            root_pub: Vec<u8>,
            snaps: StdHashMap<(u64, bool), Vec<u8>>,
            transport: Arc<IrohTransport>,
            local_id: MeshId,
        }

        fn corpus() -> &'static Corpus {
            static C: OnceLock<Corpus> = OnceLock::new();
            C.get_or_init(|| {
                let rt = tokio::runtime::Runtime::new().unwrap();
                let root = MeshRoot::generate();
                let id = [1u8; 32];
                let members = [(id, "00000000-0000-4000-8000-0000000000da")];
                let snaps = (1..10u64)
                    .flat_map(|e| {
                        [false, true].map(|revoke| {
                            let revoked: &[&str] = if revoke {
                                &["00000000-0000-4000-8000-0000000000da"]
                            } else {
                                &[]
                            };
                            ((e, revoke), snapshot_bytes(&root, e, &members, revoked))
                        })
                    })
                    .collect();
                let secret = random_secret();
                let local_id = *secret.public().as_bytes();
                let transport = rt.block_on(async {
                    Arc::new(
                        IrohTransport::bind_local(
                            secret,
                            vec![PRESENCE_ALPN.to_vec()],
                            AdmissionHook::new(Arc::new(RwLock::new(AuthorizedSet::default()))),
                        )
                        .await
                        .unwrap()
                        .0,
                    )
                });
                // Keep the endpoint's background tasks alive for the whole
                // test process.
                std::mem::forget(rt);
                Corpus {
                    root_pub: root.root_public_sec1(),
                    snaps,
                    transport,
                    local_id,
                }
            })
        }

        fn bare_core(c: &Corpus) -> SupervisorCore {
            let (tx, rx) = mpsc::channel(4);
            drop(rx); // leaf sends are `let _` — nothing under test sends
            SupervisorCore {
                transport: c.transport.clone(),
                registrar: Registrar::detached(),
                authorized: Arc::new(RwLock::new(AuthorizedSet::default())),
                root_pub: c.root_pub.clone(),
                policy: VerifierPolicy::AllowDevSoftware,
                keepalive: KeepaliveConfig::default(),
                static_peers: vec![],
                local_id: c.local_id,
                rejection_throttle: Mutex::new(RejectionThrottle::default()),
                directory: BTreeMap::new(),
                coord: None,
                coord_clients: HashMap::new(),
                static_coordinator_ids: HashSet::new(),
                lapse_reported: LapseReported::default(),
                services: vec![],
                poll_interval: Duration::from_millis(50),
                coord_shutdown: None,
                installed: Arc::new(RwLock::new(InstalledSnapshot::default())),
                ceiling: Arc::new(RwLock::new(RelayCeiling::default())),
                relay_selection: None,
                relay_ops: mpsc::unbounded_channel().0,
                relay_transport_bound: false,
                relay_map_belief: vec![],
                relay_auth: None,
                relay_auth_bound: None,
                last_rebind_at: 0,
                managed_suffixes: vec![],
                relay_health: HashMap::new(),
                forced_refresh_at: HashMap::new(),
                entitlement_refresh: None,
                stripped_hint_warned: HashSet::new(),
                registry: HashMap::new(),
                last_presence: HashMap::new(),
                coordinator_sessions: HashSet::new(),
                redial: HashMap::new(),
                events: None,
                stoa_handler: None,
                inference_handler: None,
                ssh_handler: None,
                ssh_agent_handler: None,
                agent_slots: HashMap::new(),
                inference_rooms: Default::default(),
                agent_dial_flights: AgentDialFlights::default(),
                capability_key: None,
                capability_key_path: PathBuf::new(),
                last_snapshot_bytes: None,
                reevaluate_refused: Mutex::new(None),
                snapshot_floor: 0,
                keep_installs: None,
                next_conn_id: 1,
                tx,
                tasks: JoinSet::new(),
                tap: None,
                serving_started: Arc::default(),
            }
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(1024))]
            #[test]
            fn any_interleaving_resolves_to_the_highest_valid_epoch(
                seq in proptest::collection::vec(
                    (any::<bool>(), 1u64..10, any::<bool>()),
                    1..16
                )
            ) {
                let c = corpus();
                let mut core = bare_core(c);
                let mut model_epoch = 0u64;
                let mut last_file: Option<Vec<u8>> = None;
                for (i, (via_coordinator, epoch, garbage)) in seq.into_iter().enumerate() {
                    let bytes = if garbage {
                        // Unique per step so the file channel's
                        // unchanged-bytes dedup never hides it.
                        format!("garbage-{i}").into_bytes()
                    } else {
                        c.snaps[&(epoch, false)].clone()
                    };
                    if via_coordinator {
                        core.on_event(Event::CoordinatorSnapshot { bytes: bytes.clone() });
                        if !garbage && epoch > model_epoch {
                            model_epoch = epoch;
                        }
                    } else {
                        // The file channel: identical consecutive bytes are
                        // skipped (the unchanged-file dedup), otherwise the
                        // gate sees them.
                        let seen = last_file.as_deref() == Some(bytes.as_slice());
                        core.on_tick(Some(bytes.clone()), now_unix());
                        last_file = Some(bytes);
                        if !seen && !garbage && epoch > model_epoch {
                            model_epoch = epoch;
                        }
                    }
                    let set_epoch = core
                        .authorized
                        .read()
                        .unwrap_or_else(PoisonError::into_inner)
                        .epoch();
                    prop_assert_eq!(set_epoch, model_epoch);
                    prop_assert_eq!(
                        core.installed
                            .read()
                            .unwrap_or_else(PoisonError::into_inner)
                            .epoch,
                        model_epoch
                    );
                }
            }

            /// The classification model (byzantion/5.4 — the mesh half of
            /// the install-gate parity suite: the SAME strategy shape and
            /// reference model as agora's
            /// `install_gate_is_monotone_and_classifies_exactly`, over
            /// `try_install`'s shared `InstallDisposition` vocabulary).
            #[test]
            fn the_gate_is_monotone_and_classifies_exactly(
                seq in proptest::collection::vec((1u64..10, any::<bool>()), 1..24)
            ) {
                let c = corpus();
                let mut core = bare_core(c);
                let mut installed: Option<Vec<u8>> = None;
                let mut max_epoch = 0u64;
                for (epoch, revoke) in seq {
                    let bytes = c.snaps[&(epoch, revoke)].clone();
                    match core.try_install(&bytes, SnapshotSource::Publish, now_unix()) {
                        InstallDisposition::Installed { epoch: e } => {
                            prop_assert!(epoch > max_epoch, "installed a non-greater epoch");
                            prop_assert_eq!(e, epoch);
                            max_epoch = epoch;
                            installed = Some(bytes);
                        }
                        InstallDisposition::AlreadyCurrent { epoch: e } => {
                            prop_assert_eq!(e, max_epoch);
                            prop_assert_eq!(Some(&bytes), installed.as_ref());
                        }
                        InstallDisposition::RollbackRefused { current, candidate } => {
                            prop_assert_eq!(current, max_epoch);
                            prop_assert_eq!(candidate, epoch);
                            prop_assert!(epoch <= max_epoch);
                        }
                        InstallDisposition::Invalid { reason } => {
                            return Err(TestCaseError::fail(format!(
                                "honest snapshot rejected: {reason}"
                            )));
                        }
                    }
                    let set_epoch = core
                        .authorized
                        .read()
                        .unwrap_or_else(PoisonError::into_inner)
                        .epoch();
                    prop_assert_eq!(set_epoch, max_epoch);
                }
            }
        }
    }

    /// Request-scoped inference connections (2026-10-01). Every request used
    /// to leave one registered connection open on BOTH seats: the dial leg
    /// dropped its handle without closing, the serving loop waited for a
    /// second stream that never came, and iroh's transport keepalive kept
    /// the idle timeout from ever reaping it. Two real supervisors over
    /// loopback: A dials, B serves a scripted handler whose `pool_id` names
    /// the request's exit path.
    mod inference_lifecycle {
        use super::*;
        use crate::coord::{read_frame, write_frame};
        use crate::inference::{
            InfChunk, InfEnd, InfFrame, InfHeader, InferenceClient, InferenceOutcome,
            RemoteInferenceRequest, inf_frame, serve_inference_conn,
        };
        use proptest::prelude::*;
        use std::sync::atomic::{AtomicUsize, Ordering};

        const A_UUID: &str = "00000000-0000-4000-8000-0000000000e1";
        const B_UUID: &str = "00000000-0000-4000-8000-0000000000e2";
        const CLEAN_BODY: &[u8] = b"data: one\n\ndata: two\n\ndata: [DONE]\n\n";
        /// Spans two outbound frames (the 1 MiB `CHUNK_BYTES`), so the clean
        /// end proves the close waits for a multi-frame body's last byte.
        const BIG_LEN: usize = 3 * 1024 * 1024 / 2;
        /// How long the abandoning caller waits — well past a loopback dial
        /// and header write, far short of the scripted stall.
        const ABANDON_AFTER: Duration = Duration::from_millis(300);
        /// The dialing seat's own close, as its `conn_closed` line names it
        /// (a non-teardown local close folds into `local_shutdown`).
        const DIALER_CLOSE: &str = "local_shutdown";
        /// The serving seat's view of the requester's close.
        const SERVER_SEES: &str = r#"peer_closed(code=0, reason="inference-done")"#;

        /// Every way a request can end.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Exit {
            /// A multi-chunk body read through `InfEnd`.
            Clean,
            /// A body larger than one frame, read through `InfEnd`.
            Big,
            /// `InfRefused` before the header (the saturation refusal).
            Refused,
            /// The upstream fails mid-body: the stream ends without `InfEnd`.
            Truncated,
            /// The caller drops the reply's body after the first chunk while
            /// the upstream is still producing.
            Cancelled,
            /// The caller gives up before the header (drops the future).
            Abandoned,
        }

        impl Exit {
            const ALL: [Exit; 6] = [
                Exit::Clean,
                Exit::Big,
                Exit::Refused,
                Exit::Truncated,
                Exit::Cancelled,
                Exit::Abandoned,
            ];

            fn pool(self) -> &'static str {
                match self {
                    Exit::Clean => "clean",
                    Exit::Big => "big",
                    Exit::Refused => "refused",
                    Exit::Truncated => "truncated",
                    Exit::Cancelled => "cancelled",
                    Exit::Abandoned => "abandoned",
                }
            }
        }

        /// The serving seat's handler: the request's `pool_id` picks the
        /// outcome. `cancelled_upstreams` counts held bodies whose receiver
        /// the serving loop dropped — the serving half of the cancel.
        struct Scripted {
            cancelled_upstreams: Arc<AtomicUsize>,
        }

        #[async_trait::async_trait]
        impl InferenceHandler for Scripted {
            async fn refused(
                &self,
                _peer: MeshId,
                _header: &crate::inference::InfHeader,
                reason: &'static str,
            ) {
                panic!("refused {reason}");
            }

            async fn admit(
                &self,
                _peer: MeshId,
                _set: AuthorizedSet,
                _header: &crate::inference::InfHeader,
            ) -> Result<(), String> {
                Ok(())
            }

            async fn serve(
                &self,
                _peer: MeshId,
                _set: AuthorizedSet,
                header: InfHeader,
                _body: crate::inference::RequestBody,
            ) -> InferenceOutcome {
                let (tx, rx) = mpsc::channel(4);
                match header.pool_id.as_str() {
                    "refused" => {
                        return InferenceOutcome::Refused {
                            reason: "saturated".into(),
                        };
                    }
                    // Stall pre-header until the requester walks away (the
                    // serving loop then drops this future).
                    "abandoned" => return std::future::pending().await,
                    "clean" => {
                        tokio::spawn(async move {
                            for part in CLEAN_BODY.chunks(8) {
                                let _ = tx.send(Ok(part.to_vec())).await;
                            }
                        });
                    }
                    "big" => {
                        tokio::spawn(async move {
                            let _ = tx.send(Ok(vec![0xA5; BIG_LEN])).await;
                        });
                    }
                    "truncated" => {
                        tokio::spawn(async move {
                            let _ = tx.send(Ok(b"partial".to_vec())).await;
                            let _ = tx.send(Err("upstream died".into())).await;
                        });
                    }
                    "cancelled" => {
                        let cancelled = self.cancelled_upstreams.clone();
                        tokio::spawn(async move {
                            let _ = tx.send(Ok(b"first".to_vec())).await;
                            tx.closed().await;
                            cancelled.fetch_add(1, Ordering::SeqCst);
                        });
                    }
                    other => panic!("unscripted pool {other}"),
                }
                InferenceOutcome::Response {
                    status: 200,
                    headers: vec![],
                    body: rx,
                }
            }
        }

        struct Pair {
            /// The dialing seat's handle.
            a: InferenceClient,
            /// The serving seat's handle (only its registry count is read).
            b: InferenceClient,
            a_tap: mpsc::UnboundedReceiver<TapEvent>,
            b_tap: mpsc::UnboundedReceiver<TapEvent>,
            id_a: MeshId,
            id_b: MeshId,
            cancelled_upstreams: Arc<AtomicUsize>,
            token: CancellationToken,
            runs: Vec<tokio::task::JoinHandle<()>>,
            _dirs: (tempfile::TempDir, tempfile::TempDir),
        }

        async fn pair() -> Pair {
            let (dir_a, dir_b) = (custody_tempdir(), custody_tempdir());
            let id_a = load_or_create_transport_key(&dir_a.path().join("mesh/transport.key"))
                .unwrap()
                .endpoint_id();
            let id_b = load_or_create_transport_key(&dir_b.path().join("mesh/transport.key"))
                .unwrap()
                .endpoint_id();
            let root = MeshRoot::generate();
            let snap = snapshot_bytes(&root, 1, &[(id_a, A_UUID), (id_b, B_UUID)], &[]);
            let paths_a = write_paths(dir_a.path(), &root, &snap);
            let paths_b = write_paths(dir_b.path(), &root, &snap);

            let cancelled_upstreams = Arc::new(AtomicUsize::new(0));
            let mut cfg_b = config(&paths_b, inert_keepalive(), vec![]);
            cfg_b.inference_handler = Some(Arc::new(Scripted {
                cancelled_upstreams: cancelled_upstreams.clone(),
            }));
            let (b_tap, sup_b) = start_tapped(cfg_b).await;
            let static_b = StaticPeer {
                id: id_b,
                relay_url: None,
                hints: sup_b.bound_sockets(),
            };
            let (a_tap, mut sup_a) =
                start_tapped(config(&paths_a, inert_keepalive(), vec![static_b])).await;
            // The mint needs a key; the scripted handler verifies nothing.
            sup_a.core.capability_key =
                Some(proxenos_mesh_cert::CapabilityKey::from_seed(&[7u8; 32]));
            let (a, b) = (sup_a.inference_client(), sup_b.inference_client());
            let token = CancellationToken::new();
            let runs = vec![
                tokio::spawn(sup_a.run(token.clone())),
                tokio::spawn(sup_b.run(token.clone())),
            ];
            Pair {
                a,
                b,
                a_tap,
                b_tap,
                id_a,
                id_b,
                cancelled_upstreams,
                token,
                runs,
                _dirs: (dir_a, dir_b),
            }
        }

        fn request(exit: Exit) -> RemoteInferenceRequest {
            RemoteInferenceRequest {
                peer_device_uuid: B_UUID.into(),
                grant_payload: vec![1],
                on_behalf_of: "00000000-0000-0000-0000-000000000000".into(),
                pool_id: exit.pool().into(),
                flavor: "anthropic".into(),
                stream: true,
                headers: vec![],
                body: b"{}".to_vec(),
            }
        }

        /// The body to its end: `Ok` on a clean end, `Err` with what arrived
        /// before a truncation.
        async fn read_body(
            body: &mut mpsc::Receiver<Result<Vec<u8>, String>>,
        ) -> Result<Vec<u8>, Vec<u8>> {
            let mut got = Vec::new();
            loop {
                match tokio::time::timeout(PATIENCE, body.recv())
                    .await
                    .expect("body stalled")
                {
                    None => return Ok(got),
                    Some(Ok(chunk)) => got.extend_from_slice(&chunk),
                    Some(Err(_)) => return Err(got),
                }
            }
        }

        /// One request on the dialing seat, ending by `exit`; asserts the
        /// caller saw exactly that end — on the clean arms, every byte.
        async fn drive(client: InferenceClient, exit: Exit) {
            match exit {
                Exit::Abandoned => {
                    let gave_up =
                        tokio::time::timeout(ABANDON_AFTER, client.serve_remote(request(exit)))
                            .await;
                    assert!(
                        gave_up.is_err(),
                        "the scripted stall must outlast the caller"
                    );
                }
                Exit::Refused => {
                    let got = client.serve_remote(request(exit)).await;
                    assert!(
                        matches!(&got, Err(MeshCallError::Refused(r)) if r == "saturated"),
                        "{got:?}"
                    );
                }
                Exit::Clean | Exit::Big | Exit::Truncated | Exit::Cancelled => {
                    let reply = tokio::time::timeout(PATIENCE, client.serve_remote(request(exit)))
                        .await
                        .expect("serve timed out")
                        .expect("the stream must begin");
                    assert_eq!(reply.status, 200);
                    let mut body = reply.body;
                    match exit {
                        Exit::Clean => {
                            assert_eq!(read_body(&mut body).await, Ok(CLEAN_BODY.to_vec()));
                        }
                        Exit::Big => {
                            let got = read_body(&mut body).await.expect("a clean end");
                            assert!(
                                got.len() == BIG_LEN && got.iter().all(|&b| b == 0xA5),
                                "the multi-frame body arrived whole ({} bytes)",
                                got.len()
                            );
                        }
                        Exit::Truncated => {
                            assert_eq!(read_body(&mut body).await, Err(b"partial".to_vec()));
                        }
                        _ => {
                            let first = tokio::time::timeout(PATIENCE, body.recv())
                                .await
                                .expect("first chunk stalled");
                            assert_eq!(first, Some(Ok(b"first".to_vec())));
                            drop(body);
                        }
                    }
                }
            }
        }

        /// Run `groups` in order, each group's requests concurrently.
        async fn drive_groups(p: &Pair, groups: &[Vec<Exit>]) {
            for group in groups {
                let flights: Vec<_> = group
                    .iter()
                    .map(|&exit| tokio::spawn(drive(p.a.clone(), exit)))
                    .collect();
                for flight in flights {
                    flight.await.expect("a request's assertions failed");
                }
            }
        }

        /// The release, observed three ways: `requests` attributed closes on
        /// each seat (the dialer's own close; the requester's
        /// `inference-done` on the serving seat — never the serving seat's
        /// idle backstop, which names itself differently), both registries
        /// back to zero inference connections, and every cancelled upstream
        /// released on the serving seat.
        async fn assert_released(p: &mut Pair, requests: usize, cancelled: usize) {
            for (tap, peer, want, seat) in [
                (&mut p.a_tap, p.id_b, DIALER_CLOSE, "dialing"),
                (&mut p.b_tap, p.id_a, SERVER_SEES, "serving"),
            ] {
                for n in 0..requests {
                    let ev = await_tap(
                        tap,
                        "an inference conn_closed",
                        |e| matches!(e, TapEvent::Closed { peer: q, .. } if *q == peer),
                    )
                    .await;
                    let TapEvent::Closed { reason, .. } = ev else {
                        unreachable!()
                    };
                    assert_eq!(reason, want, "{seat} seat, close {n} of {requests}");
                }
            }
            assert_eq!(
                p.a.registered_connections().await.unwrap(),
                0,
                "dialing seat"
            );
            assert_eq!(
                p.b.registered_connections().await.unwrap(),
                0,
                "serving seat"
            );
            let started = std::time::Instant::now();
            while p.cancelled_upstreams.load(Ordering::SeqCst) < cancelled {
                assert!(
                    started.elapsed() < PATIENCE,
                    "a cancelled request's upstream was never released"
                );
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            // Nothing else closed: no second report for any connection.
            for tap in [&mut p.a_tap, &mut p.b_tap] {
                while let Ok(ev) = tap.try_recv() {
                    assert!(
                        !matches!(ev, TapEvent::Closed { .. }),
                        "extra close: {ev:?}"
                    );
                }
            }
        }

        async fn teardown(p: Pair) {
            p.token.cancel();
            for run in p.runs {
                run.await.unwrap();
            }
        }

        /// The table: N sequential clean requests, K concurrent ones (the
        /// fleet's normal 8–16 in flight), then every exit path alone and
        /// mixed concurrently — each request's connection closed on both
        /// seats, attributed, and every clean body whole.
        #[tokio::test]
        async fn every_request_exit_closes_its_connection_on_both_seats() {
            let mut p = pair().await;
            let mut groups: Vec<Vec<Exit>> = vec![vec![Exit::Clean]; 3];
            groups.push(vec![Exit::Clean; 8]);
            groups.extend(Exit::ALL.iter().map(|&e| vec![e]));
            groups.push(Exit::ALL.to_vec());
            groups.push(Exit::ALL.iter().rev().copied().collect());
            drive_groups(&p, &groups).await;

            let requests = groups.iter().map(Vec::len).sum();
            let cancelled = groups
                .iter()
                .flatten()
                .filter(|&&e| e == Exit::Cancelled)
                .count();
            assert_released(&mut p, requests, cancelled).await;
            teardown(p).await;
        }

        fn exit() -> impl Strategy<Value = Exit> {
            proptest::sample::select(Exit::ALL.to_vec())
        }

        proptest! {
            // Each case stands up two real supervisors: a handful of cases
            // covers the orderings the table does not pin.
            #![proptest_config(ProptestConfig::with_cases(8))]

            /// Any sequence of concurrent groups of any exits releases every
            /// connection it dialed, on both seats.
            #[test]
            fn any_mix_of_exits_releases_every_connection(
                groups in proptest::collection::vec(proptest::collection::vec(exit(), 1..=4), 1..=3),
            ) {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                rt.block_on(async {
                    let mut p = pair().await;
                    drive_groups(&p, &groups).await;
                    let requests = groups.iter().map(Vec::len).sum();
                    let cancelled =
                        groups.iter().flatten().filter(|&&e| e == Exit::Cancelled).count();
                    assert_released(&mut p, requests, cancelled).await;
                    teardown(p).await;
                });
            }
        }

        /// A member may have 288 connections here that it dialed. One more is closed and
        /// never registered; a request of our own to it is not counted, and a
        /// connection that goes makes room.
        #[tokio::test]
        async fn a_member_s_289th_connection_is_closed() {
            let (mut core, _root, _id_self, peer) = registration_order::serving_core().await;
            core.inference_handler = serve(Arc::new(StubInference));
            let connect = |core: &mut SupervisorCore, direction| {
                let conn = StubConn::with_alpn(peer, INFERENCE_ALPN);
                let registered = core.register_stub(Arc::new(conn.clone()), direction);
                (registered, conn.closes())
            };
            assert!(connect(&mut core, Direction::WeDialed).0);
            for n in 1..=288 {
                assert!(connect(&mut core, Direction::TheyDialed).0, "{n}");
            }
            let closed = vec![(CLOSE_PROTOCOL_ERROR, b"inference-connection-limit".to_vec())];
            assert_eq!(connect(&mut core, Direction::TheyDialed), (false, closed));
            assert_eq!(core.registry[&peer].len(), 289);
            assert!(connect(&mut core, Direction::WeDialed).0);

            let id = core.registry[&peer][1].id;
            core.terminate(
                ConnKey { peer, id },
                Input::TransportError("gone".into()),
                None,
            );
            assert!(connect(&mut core, Direction::TheyDialed).0);
        }

        /// A pre-2026-10-01 requester, by hand: the request out on `stream`.
        async fn write_request(stream: &mut Box<dyn MeshStream>, exit: Exit) {
            let frames = [
                inf_frame::Body::Header(InfHeader {
                    envelope: None,
                    pool_id: exit.pool().into(),
                    flavor: "anthropic".into(),
                    stream: true,
                    headers: vec![],
                }),
                inf_frame::Body::Chunk(InfChunk {
                    data: b"{}".to_vec(),
                }),
                inf_frame::Body::End(InfEnd {}),
            ];
            for body in frames {
                write_frame(stream, &InfFrame { body: Some(body) })
                    .await
                    .unwrap();
            }
        }

        /// ...and the response in, to its `InfEnd` (`Ok(body)`) or
        /// `InfRefused` (`Err(reason)`).
        async fn read_response(stream: &mut Box<dyn MeshStream>) -> Result<Vec<u8>, String> {
            let mut body = Vec::new();
            loop {
                let frame: InfFrame = tokio::time::timeout(PATIENCE, read_frame(stream))
                    .await
                    .expect("response stalled")
                    .expect("response frame");
                match frame.body {
                    Some(inf_frame::Body::Progress(_) | inf_frame::Body::RespHeader(_)) => {}
                    Some(inf_frame::Body::Chunk(c)) => body.extend_from_slice(&c.data),
                    Some(inf_frame::Body::End(_)) => return Ok(body),
                    Some(inf_frame::Body::Refused(r)) => return Err(r.reason),
                    other => panic!("unexpected frame {other:?}"),
                }
            }
        }

        fn is_open(conn: &dyn MeshConn) -> bool {
            use std::future::Future as _;
            let closed = conn.closed();
            let mut closed = std::pin::pin!(closed);
            let waker = std::task::Waker::noop();
            closed
                .as_mut()
                .poll(&mut std::task::Context::from_waker(waker))
                .is_pending()
        }

        /// The serving seat's backstop for a requester that never closes (a
        /// pre-fix one): it closes the connection `inference-idle` once the
        /// connection has sat `linger` with no stream in progress — never
        /// while the requester still holds a stream, however slowly it
        /// reads, so the close cannot cut a response short; a connection
        /// that never carried a stream is reaped the same way; and a second
        /// stream opened in time is still served (the sequential door).
        #[tokio::test]
        async fn the_serving_seat_reaps_what_a_requester_leaves_open() {
            let linger = Duration::from_millis(400);
            let (sk_a, sk_b) = (random_secret(), random_secret());
            let (id_a, id_b) = (*sk_a.public().as_bytes(), *sk_b.public().as_bytes());
            let root = MeshRoot::generate();
            let snap = snapshot_bytes(&root, 1, &[(id_a, A_UUID), (id_b, B_UUID)], &[]);
            let set = Arc::new(RwLock::new(set_from(&snap, &root.root_public_sec1())));
            let a = IrohTransport::bind_local(
                sk_a,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(set.clone()),
            )
            .await
            .unwrap()
            .0;
            let b = IrohTransport::bind_local(
                sk_b,
                vec![INFERENCE_ALPN.to_vec()],
                AdmissionHook::new(set.clone()),
            )
            .await
            .unwrap()
            .0;
            let b_hints = b.bound_sockets();
            let handler: Arc<dyn InferenceHandler> = Arc::new(Scripted {
                cancelled_upstreams: Arc::new(AtomicUsize::new(0)),
            });
            // Accept + serve one connection the supervisor's way, KEEPING a
            // handle (the registry's): only an explicit close ends it then.
            let serve = || async {
                let (dialed, accepted) =
                    tokio::join!(a.dial_for_test(id_b, &b_hints, INFERENCE_ALPN), b.accept());
                let accepted = accepted.unwrap().into_conn_for_test();
                tokio::spawn(serve_inference_conn(
                    accepted.clone(),
                    Served::new(handler.clone()).behind(CarrierGate::new(id_a, set.clone())),
                    crate::inference::MemberRooms::default().of(id_a),
                    linger,
                ));
                (dialed.unwrap(), accepted)
            };

            let (conn, _registry_handle) = serve().await;
            // A SLOW reader: nothing read for three lingers after the
            // request — the response must still arrive whole.
            let mut s1 = conn.open_stream().await.unwrap();
            write_request(&mut s1, Exit::Clean).await;
            tokio::time::sleep(linger * 3).await;
            assert_eq!(read_response(&mut s1).await, Ok(CLEAN_BODY.to_vec()));
            // Holding the read-out stream holds the clock off too.
            tokio::time::sleep(linger * 3).await;
            assert!(is_open(&*conn), "closed while the requester held a stream");
            // Ending the stream starts the linger; a second stream opened
            // within it is served.
            drop(s1);
            let mut s2 = conn.open_stream().await.unwrap();
            write_request(&mut s2, Exit::Refused).await;
            assert_eq!(read_response(&mut s2).await, Err("saturated".into()));
            drop(s2);
            let ended = std::time::Instant::now();
            let cause = tokio::time::timeout(PATIENCE, conn.closed())
                .await
                .expect("the serving seat must reap an idle connection");
            assert!(ended.elapsed() >= linger, "reaped inside the linger");
            assert_eq!(
                cause,
                CloseCause::Peer {
                    code: u64::from(CLOSE_SHUTDOWN),
                    reason: b"inference-idle".to_vec(),
                }
            );

            // A connection that never carries a stream is reaped the same way.
            let (bare, _registry_handle) = serve().await;
            let cause = tokio::time::timeout(PATIENCE, bare.closed())
                .await
                .expect("a never-used connection must be reaped");
            assert!(
                matches!(cause, CloseCause::Peer { ref reason, .. } if reason == b"inference-idle")
            );
        }
    }

    /// stoa (owed release-readiness t13/104; rr-stoa-plan3-1 (G)): the
    /// outbound stoa call is request-scoped, and its own close is what ends
    /// the connection (iroh's keepalive holds a reachable peer's idle
    /// connection open, the `stoa` module docs). Every exit after the dial
    /// drops the one guard `stoa::call_inner` holds. This pins it on the
    /// three exits a scripted serving seat produces at once: a body, a
    /// refusal, and a response with no body. The stream-open, write,
    /// read-error and response-timeout exits drop the same guard and are not
    /// driven here (the response timeout is 30 s).
    mod stoa_lifecycle {
        use super::*;
        use crate::stoa::{
            StoaHandler, StoaQueryAuditResult, StoaRefused, StoaRequest, StoaResponse,
            stoa_request, stoa_response,
        };

        const A_UUID: &str = "00000000-0000-4000-8000-0000000000f1";
        const B_UUID: &str = "00000000-0000-4000-8000-0000000000f2";
        /// The serving seat's view of the requester's close.
        const SERVER_SEES: &str = r#"peer_closed(code=0, reason="stoa-done")"#;

        /// The exits a serving seat can choose.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Exit {
            /// A query-audit body.
            Clean,
            /// A refusal body.
            Refused,
            /// A response frame with no body: the caller's protocol error.
            NoBody,
        }

        impl Exit {
            const ALL: [Exit; 3] = [Exit::Clean, Exit::Refused, Exit::NoBody];

            fn script(self) -> &'static str {
                match self {
                    Exit::Clean => "clean",
                    Exit::Refused => "refused",
                    Exit::NoBody => "no-body",
                }
            }
        }

        /// The serving seat's handler: the request's `event_kind_filter`
        /// picks the response.
        struct Scripted;

        #[async_trait::async_trait]
        impl StoaHandler for Scripted {
            async fn handle(
                &self,
                _peer: MeshId,
                _set: AuthorizedSet,
                request: StoaRequest,
            ) -> StoaResponse {
                let Some(stoa_request::Op::QueryAudit(query)) = request.op else {
                    panic!("unscripted op");
                };
                let body = match query.event_kind_filter.as_str() {
                    "clean" => Some(stoa_response::Body::QueryAudit(StoaQueryAuditResult {
                        origin_device_uuid: B_UUID.into(),
                        response: Some(Default::default()),
                    })),
                    "refused" => Some(stoa_response::Body::Refused(StoaRefused {
                        reason: "scripted".into(),
                    })),
                    "no-body" => None,
                    other => panic!("unscripted exit {other}"),
                };
                StoaResponse { body }
            }
        }

        /// One request from the dialing seat, ending by `exit`; asserts the
        /// caller saw exactly that end.
        async fn drive(client: crate::stoa::StoaClient, exit: Exit) {
            let got = tokio::time::timeout(
                PATIENCE,
                client.query_peer_audit(
                    B_UUID.into(),
                    vec![1],
                    "00000000-0000-0000-0000-000000000000".into(),
                    proxenos_proto::ipc::QueryAuditLogRequest {
                        since_sequence: None,
                        limit: 1,
                        event_kind_filter: exit.script().into(),
                    },
                ),
            )
            .await
            .expect("the call timed out");
            match exit {
                Exit::Clean => {
                    assert_eq!(got.expect("a body").origin_device_uuid, B_UUID);
                }
                Exit::Refused => {
                    assert!(
                        matches!(&got, Err(MeshCallError::Refused(r)) if r == "scripted"),
                        "{:?}",
                        got.err()
                    );
                }
                Exit::NoBody => {
                    assert!(
                        matches!(&got, Err(MeshCallError::Protocol(_))),
                        "{:?}",
                        got.err()
                    );
                }
            }
        }

        /// The table: each exit alone, all three at once, then four clean
        /// requests at once. Each request's connection closes on the
        /// serving seat with the requester's `stoa-done`, nothing else closes
        /// there, and the dialing seat's registry entry leaves with the call.
        #[tokio::test]
        async fn every_stoa_call_exit_closes_its_connection() {
            let (dir_a, dir_b) = (custody_tempdir(), custody_tempdir());
            let id_a = load_or_create_transport_key(&dir_a.path().join("mesh/transport.key"))
                .unwrap()
                .endpoint_id();
            let id_b = load_or_create_transport_key(&dir_b.path().join("mesh/transport.key"))
                .unwrap()
                .endpoint_id();
            let root = MeshRoot::generate();
            let snap = snapshot_bytes(&root, 1, &[(id_a, A_UUID), (id_b, B_UUID)], &[]);
            let paths_a = write_paths(dir_a.path(), &root, &snap);
            let paths_b = write_paths(dir_b.path(), &root, &snap);

            let mut cfg_b = config(&paths_b, inert_keepalive(), vec![]);
            cfg_b.stoa_handler = Some(Arc::new(Scripted));
            let (mut b_tap, sup_b) = start_tapped(cfg_b).await;
            let static_b = StaticPeer {
                id: id_b,
                relay_url: None,
                hints: sup_b.bound_sockets(),
            };
            let (mut a_tap, mut sup_a) =
                start_tapped(config(&paths_a, inert_keepalive(), vec![static_b])).await;
            // The mint needs a key; the scripted handler verifies nothing.
            sup_a.core.capability_key =
                Some(proxenos_mesh_cert::CapabilityKey::from_seed(&[7u8; 32]));
            let client = sup_a.stoa_client();
            let token = CancellationToken::new();
            let runs = [
                tokio::spawn(sup_a.run(token.clone())),
                tokio::spawn(sup_b.run(token.clone())),
            ];

            let mut groups: Vec<Vec<Exit>> = Exit::ALL.iter().map(|&e| vec![e]).collect();
            groups.push(Exit::ALL.to_vec());
            groups.push(vec![Exit::Clean; 4]);
            for group in &groups {
                let flights: Vec<_> = group
                    .iter()
                    .map(|&exit| tokio::spawn(drive(client.clone(), exit)))
                    .collect();
                for flight in flights {
                    flight.await.expect("a request's assertions failed");
                }
            }

            let requests: usize = groups.iter().map(Vec::len).sum();
            for n in 0..requests {
                let ev = await_tap(
                    &mut b_tap,
                    "a stoa conn_closed",
                    |e| matches!(e, TapEvent::Closed { peer, .. } if *peer == id_a),
                )
                .await;
                let TapEvent::Closed { reason, .. } = ev else {
                    unreachable!()
                };
                assert_eq!(reason, SERVER_SEES, "close {n} of {requests}");
            }
            // The dialing seat registered each call's connection, and each
            // registry entry leaves with its call (the tap fires as the entry
            // is removed). The presence connection to the same peer stays up
            // until shutdown, so it adds no close here.
            for n in 0..requests {
                let ev = await_tap(
                    &mut a_tap,
                    "the dialing seat's stoa conn_closed",
                    |e| matches!(e, TapEvent::Closed { peer, .. } if *peer == id_b),
                )
                .await;
                let TapEvent::Closed { reason, .. } = ev else {
                    unreachable!()
                };
                assert_eq!(reason, "local_shutdown", "entry {n} of {requests}");
            }
            // "Nothing else closes there": a close that lands after the
            // counted ones must be seen, so the tap is watched for QUIET
            // before shutdown, not merely drained of what is already queued.
            // Measured 2026-11-26 on one macOS arm64 machine (30 runs, 150 closes): a close
            // reached the tap at most 4,074 us after its requests finished,
            // and in no run did another close follow within 2 s; the seat's
            // next events (registered, presence, path report) came 939 ms or more
            // after the last close. QUIET is about 60 times the worst close
            // and ends well before those events, which are not closes anyway.
            const QUIET: Duration = Duration::from_millis(250);
            let quiet_until = tokio::time::Instant::now() + QUIET;
            // A tap that closed sees nothing, so it fails rather than reading
            // as a quiet window.
            loop {
                match tokio::time::timeout_at(quiet_until, b_tap.recv()).await {
                    Err(_) => break,
                    Ok(None) => {
                        panic!("the serving seat's tap closed before the quiet window ended")
                    }
                    Ok(Some(ev)) => assert!(
                        !matches!(ev, TapEvent::Closed { .. }),
                        "extra close: {ev:?}"
                    ),
                }
            }

            token.cancel();
            for run in runs {
                run.await.unwrap();
            }
        }
    }

    /// Coordinator-roles part 1, milestone 2: the ordering of the two
    /// request-scoped outbound legs against registration, and of registration
    /// against the tasks it starts.
    mod registration_order {
        use super::*;
        use crate::coord::{read_frame, write_frame};
        use crate::outbound::RequestConn;
        use crate::stoa::{StoaRequest, StoaResponse};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        pub(super) const SELF_UUID: &str = "00000000-0000-4000-8000-0000000000a1";
        pub(super) const TARGET_UUID: &str = "00000000-0000-4000-8000-0000000000a2";

        /// The two request-scoped legs.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Leg {
            Stoa,
            Inference,
        }

        impl Leg {
            const ALL: [Leg; 2] = [Leg::Stoa, Leg::Inference];

            fn alpn(self) -> &'static [u8] {
                match self {
                    Leg::Stoa => STOA_ALPN,
                    Leg::Inference => INFERENCE_ALPN,
                }
            }

            fn done(self) -> &'static [u8] {
                match self {
                    Leg::Stoa => b"stoa-done",
                    Leg::Inference => b"inference-done",
                }
            }
        }

        /// What a leg hands back: an inference request's stream and guard, or
        /// nothing for a stoa call that read a response body.
        type Outcome = Result<Option<(Box<dyn MeshStream>, RequestConn)>, crate::MeshCallError>;

        /// One real leg over loopback to a raw target, with the test standing
        /// in for the supervisor loop: the registration event is in its hands.
        struct Rig {
            leg: tokio::task::JoinHandle<Outcome>,
            loop_rx: mpsc::Receiver<Event>,
            /// The target's end of the leg's connection.
            at_target: Arc<dyn MeshConn>,
            /// What the leg's own bind promotes with.
            registrar: Registrar,
            _ends: (Arc<IrohTransport>, Arc<IrohTransport>),
        }

        async fn rig(leg: Leg) -> Rig {
            let (sk, sk_target) = (random_secret(), random_secret());
            let (id, id_target) = (*sk.public().as_bytes(), *sk_target.public().as_bytes());
            let root = MeshRoot::generate();
            let snap = snapshot_bytes(&root, 1, &[(id, SELF_UUID), (id_target, TARGET_UUID)], &[]);
            let set = Arc::new(RwLock::new(set_from(&snap, &root.root_public_sec1())));
            let bind = async |sk| {
                let (transport, registrar) = IrohTransport::bind_local(
                    sk,
                    vec![leg.alpn().to_vec()],
                    AdmissionHook::new(set.clone()),
                )
                .await
                .unwrap();
                (Arc::new(transport), registrar)
            };
            let ((dialer, registrar), (target, _)) = (bind(sk).await, bind(sk_target).await);
            let hints = target.bound_sockets();
            let accepting = tokio::spawn({
                let target = target.clone();
                async move { target.accept().await }
            });
            let (loop_tx, loop_rx) = mpsc::channel(4);
            let transport = dialer.clone();
            let leg = tokio::spawn(async move {
                match leg {
                    Leg::Stoa => {
                        let (reply, outcome) = oneshot::channel();
                        stoa::call(
                            transport,
                            id_target,
                            None,
                            hints,
                            StoaRequest::default(),
                            loop_tx,
                            reply,
                        )
                        .await;
                        outcome.await.expect("the leg answers").map(|_| None)
                    }
                    Leg::Inference => {
                        let (reply, outcome) = oneshot::channel();
                        inference::dial(
                            transport,
                            id_target,
                            None,
                            hints,
                            CapabilityEnvelope::default(),
                            loop_tx,
                            reply,
                        )
                        .await;
                        outcome
                            .await
                            .expect("the leg answers")
                            .map(|(_, stream, conn)| Some((stream, conn)))
                    }
                }
            });
            let at_target = tokio::time::timeout(PATIENCE, accepting)
                .await
                .expect("the dial reaches the target")
                .unwrap()
                .unwrap()
                .into_conn_for_test();
            Rig {
                leg,
                loop_rx,
                at_target,
                registrar,
                _ends: (dialer, target),
            }
        }

        impl Rig {
            /// The leg's registration event, held: the connection to register
            /// and the answer the leg is waiting for.
            async fn held(
                &mut self,
            ) -> (
                Arc<dyn MeshConn>,
                oneshot::Sender<Option<Arc<dyn MeshConn>>>,
            ) {
                let event = tokio::time::timeout(PATIENCE, self.loop_rx.recv())
                    .await
                    .expect("the registration event is queued within the bound")
                    .expect("the registration channel stays open");
                let Event::RequestOutbound { conn, registered } = event else {
                    panic!("expected RequestOutbound");
                };
                let conn = self.registrar.promote(&conn).expect("the leg's own bind");
                (conn, registered)
            }

            async fn next_stream(&self) -> Box<dyn MeshStream> {
                tokio::time::timeout(PATIENCE, self.at_target.accept_stream())
                    .await
                    .expect("a stream reaches the target")
                    .unwrap()
            }
        }

        /// While the registration is unanswered, the leg has opened no stream,
        /// so no request byte can have left. The proof is the target's own
        /// order, not a wait: QUIC yields a peer's streams in the order they
        /// were opened, and the test opens one on the held connection, so a
        /// stream the leg opened first would be yielded first. Then the yes,
        /// and the request arrives: the control for what was held.
        #[tokio::test]
        async fn a_held_registration_lets_no_request_reach_the_target() {
            for leg in Leg::ALL {
                let mut rig = rig(leg).await;
                let (conn, registered) = rig.held().await;

                const MARK: &[u8] = b"the test's own stream";
                let mut mark = conn.open_stream().await.unwrap();
                mark.write_all(MARK).await.unwrap();
                let mut first = rig.next_stream().await;
                let mut got = [0u8; MARK.len()];
                tokio::time::timeout(PATIENCE, first.read_exact(&mut got))
                    .await
                    .unwrap_or_else(|_| panic!("{leg:?}: the leg opened a stream before the yes"))
                    .unwrap();
                assert_eq!(
                    got, MARK,
                    "{leg:?}: the leg used the connection before the yes"
                );
                assert!(
                    !rig.leg.is_finished(),
                    "{leg:?}: the leg waits for the answer"
                );

                assert!(registered.send(Some(conn)).is_ok());
                match leg {
                    Leg::Stoa => {
                        let mut request = rig.next_stream().await;
                        let _: StoaRequest = read_frame(&mut request).await.unwrap();
                        write_frame(&mut request, &StoaResponse::default())
                            .await
                            .unwrap();
                        // A response with no body is the caller's protocol
                        // error: the round trip completed.
                        let outcome = tokio::time::timeout(PATIENCE, rig.leg).await.unwrap();
                        assert!(matches!(
                            outcome.unwrap(),
                            Err(crate::MeshCallError::Protocol(_))
                        ));
                    }
                    Leg::Inference => {
                        let outcome = tokio::time::timeout(PATIENCE, &mut rig.leg).await.unwrap();
                        let (mut stream, request_conn) = outcome
                            .unwrap()
                            .unwrap_or_else(|e| panic!("registered, yet refused: {e}"))
                            .expect("an inference leg hands its stream over");
                        stream.write_all(b"r").await.unwrap();
                        let mut request = rig.next_stream().await;
                        assert_eq!(request.read_u8().await.unwrap(), b'r');
                        drop((stream, request_conn));
                    }
                }
                let cause = tokio::time::timeout(PATIENCE, rig.at_target.closed())
                    .await
                    .expect("the request's end closes its connection");
                assert_eq!(
                    cause,
                    CloseCause::Peer {
                        code: u64::from(CLOSE_SHUTDOWN),
                        reason: leg.done().to_vec(),
                    },
                    "{leg:?}"
                );
            }
        }

        /// The ways a leg can be left without a yes.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum NoYes {
            /// The peer left the set during the dial.
            Refused,
            /// The answer is dropped unsent while the loop still runs.
            AnswerLost,
            /// The loop stops with the event taken and the answer pending.
            StoppedWhilePending,
            /// The loop stops with the event still queued.
            StoppedWhileQueued,
        }

        /// Each of them, on each leg: the caller gets its error promptly, the
        /// leg closes the connection itself, and the target never sees a
        /// stream. The stand-in loop closes nothing, so every close here is
        /// the leg's own.
        #[tokio::test]
        async fn a_leg_without_a_yes_closes_its_connection_and_opens_no_stream() {
            for leg in Leg::ALL {
                for ending in [
                    NoYes::Refused,
                    NoYes::AnswerLost,
                    NoYes::StoppedWhilePending,
                    NoYes::StoppedWhileQueued,
                ] {
                    let at = format!("{leg:?} {ending:?}");
                    let mut rig = rig(leg).await;
                    // Held to the end of the arm: dropping it is an ending too.
                    let mut pending = None;
                    match ending {
                        NoYes::Refused => {
                            let (_, registered) = rig.held().await;
                            assert!(registered.send(None).is_ok());
                        }
                        NoYes::AnswerLost => drop(rig.held().await),
                        NoYes::StoppedWhilePending => {
                            pending = Some(rig.held().await);
                            rig.loop_rx.close();
                        }
                        NoYes::StoppedWhileQueued => {
                            tokio::time::timeout(PATIENCE, async {
                                while rig.loop_rx.is_empty() {
                                    tokio::task::yield_now().await;
                                }
                            })
                            .await
                            .expect("the registration event is queued within the bound");
                            rig.loop_rx.close();
                        }
                    }
                    let outcome = tokio::time::timeout(PATIENCE, rig.leg)
                        .await
                        .unwrap_or_else(|_| panic!("{at}: the leg is still waiting"))
                        .unwrap();
                    let reason: &[u8] = match (ending, outcome.map(|_| ())) {
                        (NoYes::Refused, Err(crate::MeshCallError::Unreachable(_))) => leg.done(),
                        (NoYes::Refused, other) => panic!("{at}: {other:?}"),
                        (_, Err(crate::MeshCallError::SupervisorStopped)) => b"shutdown",
                        (_, other) => panic!("{at}: {other:?}"),
                    };
                    let stream = tokio::time::timeout(PATIENCE, rig.at_target.accept_stream())
                        .await
                        .unwrap_or_else(|_| panic!("{at}: the connection stays open"));
                    assert!(stream.is_err(), "{at}: a stream reached the target");
                    assert_eq!(
                        rig.at_target.closed().await,
                        CloseCause::Peer {
                            code: u64::from(CLOSE_SHUTDOWN),
                            reason: reason.to_vec(),
                        },
                        "{at}"
                    );
                    drop(pending);
                }
            }
        }

        /// A deterministic core with every service on, whose installed set
        /// holds the peer of the returned id.
        pub(super) async fn serving_core() -> (SupervisorCore, MeshRoot, MeshId, MeshId) {
            let (mut core, authorized, root, id_self, _) = heal_rig().await;
            let id_peer = *random_secret().public().as_bytes();
            let snap = snapshot_bytes(
                &root,
                1,
                &[(id_self, SELF_UUID), (id_peer, TARGET_UUID)],
                &[],
            );
            assert!(
                core.try_install(&snap, SnapshotSource::File, now_unix())
                    .installed()
            );
            core.stoa_handler = serve(StubHandler::new());
            core.inference_handler = serve(Arc::new(StubInference));
            core.ssh_handler = serve(Arc::new(StubSsh {
                admit: true,
                retain: true,
            }));
            core.ssh_agent_handler = serve(StubAgent::retaining(&[]));
            core.coord = Some(Arc::new(CoordServerState::new(
                root.root_public_sec1(),
                authorized,
                core.installed.clone(),
            )));
            (core, root, id_self, id_peer)
        }

        /// Insert, check, start: a connection whose peer is not in the current
        /// set starts no task on any protocol, so nothing can serve it or ping
        /// it, leaves no registry entry, and is never reported connected. The
        /// member's own connection on the same protocol is the control: it
        /// starts its tasks.
        #[tokio::test]
        async fn a_refused_registration_starts_no_task_on_any_protocol() {
            for alpn in [
                PRESENCE_ALPN,
                COORD_ALPN,
                STOA_ALPN,
                INFERENCE_ALPN,
                SSH_ALPN,
                crate::SSH_AGENT_ALPN,
            ] {
                let at = String::from_utf8_lossy(alpn);
                let (mut core, _root, _, id_peer) = serving_core().await;
                let (tap, mut tapped) = mpsc::unbounded_channel();
                core.tap = Some(tap);
                let id_gone = *random_secret().public().as_bytes();

                let refused = StubConn::with_alpn(id_gone, alpn);
                assert!(
                    !core.register_stub(Arc::new(refused.clone()), Direction::TheyDialed),
                    "{at}"
                );
                assert!(core.tasks.is_empty(), "{at}: a task started");
                assert_eq!(
                    refused.closes(),
                    vec![(CLOSE_REVOKED, b"revoked".to_vec())],
                    "{at}"
                );
                assert!(core.registry.is_empty(), "{at}: an entry is left");
                while let Ok(ev) = tapped.try_recv() {
                    assert!(
                        !matches!(ev, TapEvent::Presence { .. }),
                        "{at}: reported {ev:?}"
                    );
                }

                let member = StubConn::with_alpn(id_peer, alpn);
                assert!(
                    core.register_stub(Arc::new(member.clone()), Direction::TheyDialed),
                    "{at}"
                );
                assert!(core.tasks.len() >= 2, "{at}: the control starts its tasks");
                assert!(member.closes().is_empty(), "{at}");
            }
        }

        /// A candidate of some other bind, accepted or dialed, is never used: the
        /// registrar gives nothing for it, and the connection closes. The core's own
        /// candidate is the control.
        #[tokio::test]
        async fn a_candidate_of_another_bind_is_closed_and_never_served() {
            let (mut core, _root, _, id_peer) = serving_core().await;
            // An accepted one has its watcher and its serving task, a dialed one
            // its watcher.
            for (side, tasks) in [(ConnSide::Incoming, 2), (ConnSide::Outgoing, 1)] {
                let stub = StubConn::with_alpn(id_peer, STOA_ALPN);
                let foreign = Registrar::detached().candidate_over(Arc::new(stub.clone()), side);
                let before = core.tasks.len();
                let entries = core.registry.get(&id_peer).map_or(0, Vec::len);
                assert!(core.register(Arc::new(foreign)).is_none(), "{side:?}");
                assert_eq!(core.tasks.len(), before, "{side:?}: a task started");
                assert_eq!(
                    core.registry.get(&id_peer).map_or(0, Vec::len),
                    entries,
                    "{side:?}: an entry is left"
                );
                assert_eq!(
                    stub.closes(),
                    vec![(CLOSE_PROTOCOL_ERROR, b"foreign-candidate".to_vec())],
                    "{side:?}"
                );

                let stub = StubConn::with_alpn(id_peer, STOA_ALPN);
                let own = core.registrar.candidate_over(Arc::new(stub.clone()), side);
                assert!(core.register(Arc::new(own)).is_some(), "{side:?}: control");
                assert_eq!(core.tasks.len(), before + tasks, "{side:?}: control");
                assert!(stub.closes().is_empty(), "{side:?}: control");
                assert_eq!(
                    core.registry[&id_peer].len(),
                    entries + 1,
                    "{side:?}: control"
                );
            }
        }

        /// What registering an outbound request connection buys and shows, for
        /// each leg. The sweep after a revoking install closes it, the answer
        /// for a peer already gone is no, and a peer known only by such a
        /// connection reads not present in the status the fleet puller acts on
        /// (an inbound stoa connection gives the same row).
        #[tokio::test]
        async fn an_outbound_request_connection_is_swept_and_is_never_presence() {
            for leg in Leg::ALL {
                let (mut core, root, id_self, id_peer) = serving_core().await;
                // A seat that serves neither still registers what it dials.
                core.stoa_handler = None;
                core.inference_handler = None;
                let outbound = async |core: &mut SupervisorCore, conn: &StubConn| {
                    let (registered, registration) = oneshot::channel();
                    core.on_event(Event::RequestOutbound {
                        conn: core.dialed(Arc::new(conn.clone())),
                        registered,
                    });
                    registration.await.unwrap().is_some()
                };

                let live = StubConn::with_alpn(id_peer, leg.alpn());
                assert!(outbound(&mut core, &live).await, "{leg:?}");
                let statuses = core.peer_statuses();
                assert_eq!(statuses.len(), 1, "{leg:?}");
                assert_eq!(statuses[0].endpoint_id, id_peer, "{leg:?}");
                assert!(!statuses[0].present, "{leg:?}");

                let revoking = snapshot_bytes(&root, 2, &[(id_self, SELF_UUID)], &[TARGET_UUID]);
                core.on_tick(Some(revoking), now_unix());
                let revoked = vec![(CLOSE_REVOKED, b"revoked".to_vec())];
                assert_eq!(live.closes(), revoked, "{leg:?}: the sweep");
                assert!(core.registry.is_empty(), "{leg:?}");

                let late = StubConn::with_alpn(id_peer, leg.alpn());
                assert!(
                    !outbound(&mut core, &late).await,
                    "{leg:?}: revoked mid-dial"
                );
                assert_eq!(late.closes(), revoked, "{leg:?}: the registration");
                assert!(core.registry.is_empty(), "{leg:?}");
            }
        }
    }

    /// Coordinator-roles part 1, pin 15: a connection this seat dialed carries
    /// nothing before its registration says yes. The production leg dials a
    /// real target, the test holds its registration event across an install,
    /// and the target keeps the earlier member list, so no close or refusal
    /// seen there is its own.
    mod dialed_candidates {
        use super::registration_order::{SELF_UUID, TARGET_UUID, serving_core};
        use super::*;
        use crate::coord::write_frame;
        use crate::stoa::{StoaRequest, StoaResponse};
        use std::sync::atomic::Ordering::SeqCst;
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        const OTHER_UUID: &str = "00000000-0000-4000-8000-0000000000a4";
        /// What a peer reads when a seat without a key closes what it dialed.
        const NO_KEY_HERE: &[u8] = b"dialer-has-no-capability-key";
        const MARK: &[u8; 21] = b"the test's own stream";

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Leg {
            Presence,
            Stoa,
            Inference,
            Ssh,
            Agent,
        }

        impl Leg {
            const ALL: [Self; 5] = [
                Self::Presence,
                Self::Stoa,
                Self::Inference,
                Self::Ssh,
                Self::Agent,
            ];

            fn alpn(self) -> &'static [u8] {
                match self {
                    Self::Presence => PRESENCE_ALPN,
                    Self::Stoa => STOA_ALPN,
                    Self::Inference => INFERENCE_ALPN,
                    Self::Ssh => SSH_ALPN,
                    Self::Agent => crate::SSH_AGENT_ALPN,
                }
            }
        }

        /// What happens while the registration is held.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Meanwhile {
            /// The installed list drops the target's key.
            KeyDropped,
            /// The installed list drops this seat's own key.
            OwnKeyDropped,
            /// The installed list has no such member.
            Removed,
            /// The event is lost, and with it the answer.
            Lost,
            /// The installed list drops another member's key: the control.
            AnotherDropped,
        }

        /// Start `leg` as production does. The handle gives whether the caller
        /// got what it asked for; presence has no caller.
        fn start(
            core: &mut SupervisorCore,
            leg: Leg,
            target: MeshId,
            hints: Vec<SocketAddr>,
        ) -> Option<tokio::task::JoinHandle<Result<(), MeshCallError>>> {
            let (transport, tx) = (core.transport.clone(), core.tx.clone());
            Some(match leg {
                Leg::Presence => {
                    core.static_peers = vec![StaticPeer {
                        id: target,
                        relay_url: None,
                        hints,
                    }];
                    core.reconcile_redials();
                    return None;
                }
                Leg::Stoa => tokio::spawn(async move {
                    let (reply, answer) = oneshot::channel();
                    let request = StoaRequest::default();
                    stoa::call(transport, target, None, hints, request, tx, reply).await;
                    answer.await.expect("the leg answers").map(|_| ())
                }),
                Leg::Inference => tokio::spawn(async move {
                    let (reply, answer) = oneshot::channel();
                    let envelope = CapabilityEnvelope::default();
                    inference::dial(transport, target, None, hints, envelope, tx, reply).await;
                    let (_, mut stream, _conn) = answer.await.expect("the leg answers")?;
                    // A stream reaches its peer with its first byte, which is
                    // the caller's to send.
                    stream.write_all(b"r").await.unwrap();
                    let _ = stream.read_u8().await;
                    Ok(())
                }),
                Leg::Ssh => tokio::spawn(async move {
                    let (reply, answer) = oneshot::channel();
                    let service = "ssh".to_string();
                    crate::ssh::dial(
                        transport,
                        target,
                        None,
                        hints,
                        None,
                        vec![],
                        service,
                        tx,
                        reply,
                    )
                    .await;
                    answer.await.expect("the leg answers").map(|_| ())
                }),
                Leg::Agent => tokio::spawn(async move {
                    let (reply, answer) = oneshot::channel();
                    let open = crate::ssh_agent::AgentOpen {
                        correlation_id: "a-test".into(),
                        principal: None,
                    };
                    crate::ssh_agent::dial(transport, target, None, hints, None, open, tx, reply)
                        .await;
                    answer.await.expect("the leg answers").map(|_| ())
                }),
            })
        }

        /// While the registration is held the leg has opened no stream: the test
        /// opens one on the held connection, and the target, which yields a
        /// peer's streams in the order they were opened, yields that one first.
        /// After it the leg never gets a connection, whichever way the yes stays
        /// out. The caller's error is registration's own no and not a failed
        /// stream's, the target sees the close, and no task of the connection
        /// has run. The control takes the same path across an install that
        /// changes another member, and its stream or its tasks appear.
        #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
        async fn a_dialed_connection_carries_nothing_before_registrations_yes() {
            for leg in Leg::ALL {
                for held in [
                    Meanwhile::KeyDropped,
                    Meanwhile::OwnKeyDropped,
                    Meanwhile::Removed,
                    Meanwhile::Lost,
                    Meanwhile::AnotherDropped,
                ] {
                    let at = format!("{leg:?} {held:?}");
                    let (mut core, root, _, id_other) = serving_core().await;
                    let (sk_self, sk_target) = (random_secret(), random_secret());
                    let (id_self, id_target) =
                        (*sk_self.public().as_bytes(), *sk_target.public().as_bytes());
                    let members = [
                        (id_self, SELF_UUID),
                        (id_target, TARGET_UUID),
                        (id_other, OTHER_UUID),
                    ];
                    let admitting = snapshot_bytes(&root, 2, &members, &[]);
                    assert!(
                        core.try_install(&admitting, SnapshotSource::File, now_unix())
                            .installed()
                    );
                    let (seat, registrar) = IrohTransport::bind_local(
                        sk_self,
                        vec![leg.alpn().to_vec()],
                        AdmissionHook::new(core.authorized.clone()),
                    )
                    .await
                    .unwrap();
                    (core.transport, core.registrar) = (Arc::new(seat), registrar);
                    core.local_id = id_self;
                    let (tx, mut events) = mpsc::channel(8);
                    core.tx = tx;
                    let target_set = set_from(&admitting, &root.root_public_sec1());
                    let (target, _) = IrohTransport::bind_local(
                        sk_target,
                        vec![leg.alpn().to_vec()],
                        AdmissionHook::new(Arc::new(RwLock::new(target_set))),
                    )
                    .await
                    .unwrap();

                    let caller = start(&mut core, leg, id_target, target.bound_sockets());
                    let at_target = tokio::time::timeout(PATIENCE, target.accept())
                        .await
                        .unwrap_or_else(|_| panic!("{at}: the dial reaches the target"))
                        .unwrap()
                        .into_conn_for_test();
                    let event = tokio::time::timeout(PATIENCE, events.recv())
                        .await
                        .unwrap_or_else(|_| panic!("{at}: the registration is asked for"))
                        .unwrap();
                    let started = core.serving_started.clone();
                    {
                        let candidate = match &event {
                            Event::Dialed { conn, .. } => conn,
                            Event::RequestOutbound { conn, .. }
                            | Event::SshOutbound { conn, .. }
                            | Event::AgentOutbound { conn, .. } => &**conn,
                            _ => panic!("{at}: not a registration"),
                        };
                        let conn = core.registrar.promote(candidate).unwrap();
                        let mut mark = conn.open_stream().await.unwrap();
                        mark.write_all(MARK).await.unwrap();
                        let first = tokio::time::timeout(PATIENCE, async {
                            let mut first = at_target.accept_stream().await.unwrap();
                            let mut got = [0u8; MARK.len()];
                            first.read_exact(&mut got).await.map(|_| got)
                        })
                        .await
                        .unwrap_or_else(|_| panic!("{at}: a stream was opened before the mark"));
                        assert_eq!(&first.unwrap(), MARK, "{at}: used before the yes");
                    }

                    let next = match held {
                        Meanwhile::KeyDropped => {
                            Some(snapshot_bytes_keyless(&root, 3, &members, &[id_target]))
                        }
                        Meanwhile::OwnKeyDropped => {
                            Some(snapshot_bytes_keyless(&root, 3, &members, &[id_self]))
                        }
                        Meanwhile::Removed => {
                            Some(snapshot_bytes(&root, 3, &members, &[TARGET_UUID]))
                        }
                        Meanwhile::AnotherDropped => {
                            Some(snapshot_bytes_keyless(&root, 3, &members, &[id_other]))
                        }
                        Meanwhile::Lost => None,
                    };
                    if let Some(next) = next {
                        assert!(
                            core.try_install(&next, SnapshotSource::File, now_unix())
                                .installed(),
                            "{at}"
                        );
                        core.on_event(event);
                    } else {
                        drop(event);
                    }

                    if held == Meanwhile::AnotherDropped {
                        if leg == Leg::Presence {
                            // Its watcher, its pinger and its attendant.
                            tokio::time::timeout(PATIENCE, async {
                                while started.load(SeqCst) < 3 {
                                    tokio::time::sleep(Duration::from_millis(1)).await;
                                }
                            })
                            .await
                            .unwrap_or_else(|_| panic!("{at}: the control starts its tasks"));
                        } else {
                            let mut stream =
                                tokio::time::timeout(PATIENCE, at_target.accept_stream())
                                    .await
                                    .unwrap_or_else(|_| panic!("{at}: the control's stream"))
                                    .unwrap();
                            let _ = write_frame(&mut stream, &StoaResponse::default()).await;
                        }
                        continue;
                    }

                    let stream = tokio::time::timeout(PATIENCE, at_target.accept_stream())
                        .await
                        .unwrap_or_else(|_| panic!("{at}: the connection stays open"));
                    assert!(stream.is_err(), "{at}: a stream reached the target");
                    let (code, reason): (u32, &[u8]) = match (held, leg) {
                        // Nobody is left to give a reason: the last handle went.
                        (Meanwhile::Lost, Leg::Presence) => (0, b""),
                        (Meanwhile::Lost, _) => (CLOSE_SHUTDOWN, b"shutdown"),
                        (Meanwhile::OwnKeyDropped, _) => (CLOSE_REVOKED, NO_KEY_HERE),
                        _ => (CLOSE_REVOKED, b"revoked"),
                    };
                    assert_eq!(
                        at_target.closed().await,
                        CloseCause::Peer {
                            code: u64::from(code),
                            reason: reason.to_vec(),
                        },
                        "{at}"
                    );
                    if let Some(caller) = caller {
                        let outcome = tokio::time::timeout(PATIENCE, caller)
                            .await
                            .unwrap_or_else(|_| panic!("{at}: the caller still waits"))
                            .unwrap();
                        match (held, outcome) {
                            (Meanwhile::Lost, Err(MeshCallError::SupervisorStopped)) => {}
                            (
                                Meanwhile::KeyDropped
                                | Meanwhile::OwnKeyDropped
                                | Meanwhile::Removed,
                                Err(MeshCallError::Unreachable(why)),
                            ) if why.contains("stopped admitting the peer") => {}
                            (_, other) => panic!("{at}: {other:?}"),
                        }
                    }
                    tokio::time::timeout(PATIENCE, async {
                        while core.tasks.join_next().await.is_some() {}
                    })
                    .await
                    .unwrap_or_else(|_| panic!("{at}: a task outlived its connection"));
                    assert_eq!(started.load(SeqCst), 0, "{at}: a task ran");
                    assert!(!core.registry.contains_key(&id_target), "{at}");
                }
            }
        }
    }

    /// Coordinator-roles part 1, pins 8, 10 and 11: a seat whose own
    /// certificate lost its capability key. The key file is still loaded, so no
    /// call stops at the mint, and every peer keeps the earlier member list, so
    /// no refusal here is a peer's.
    mod own_key_lost {
        use super::registration_order::{SELF_UUID, TARGET_UUID, serving_core};
        use super::*;
        use crate::stoa::{StoaQueryPoolsRequest, StoaRequest, stoa_request};
        use proxenos_mesh_cert::CapabilityKey;
        use std::pin::Pin;
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

        /// What a peer reads when a seat without a key closes what it dialed.
        const NO_KEY_HERE: &[u8] = b"dialer-has-no-capability-key";

        const DIALED: [&[u8]; 5] = [
            PRESENCE_ALPN,
            STOA_ALPN,
            INFERENCE_ALPN,
            SSH_ALPN,
            crate::SSH_AGENT_ALPN,
        ];

        /// The decision, with this seat's own key in it.
        #[test]
        fn the_connection_close_table() {
            use Direction::{TheyDialed, WeDialed};
            let root = MeshRoot::generate();
            let (keyed, keyless, stranger) = ([1u8; 32], [2u8; 32], [3u8; 32]);
            let other = [4u8; 32];
            let members = [
                (keyed, SELF_UUID),
                (keyless, TARGET_UUID),
                (other, "00000000-0000-4000-8000-0000000000a5"),
            ];
            let set = set_from(
                &snapshot_bytes_keyless(&root, 1, &members, &[keyless]),
                &root.root_public_sec1(),
            );
            let no_key = |end| Some(Input::Keyless { end });
            for (row, local, peer, direction, expected) in [
                ("both keyed, dialed", keyed, other, WeDialed, None),
                ("both keyed, accepted", keyed, other, TheyDialed, None),
                (
                    "own key gone, dialed",
                    keyless,
                    keyed,
                    WeDialed,
                    no_key(KeylessEnd::Local),
                ),
                ("own key gone, accepted", keyless, keyed, TheyDialed, None),
                (
                    "the peer is asked first",
                    keyless,
                    keyless,
                    WeDialed,
                    no_key(KeylessEnd::Peer),
                ),
                (
                    "and membership before any key",
                    keyless,
                    stranger,
                    WeDialed,
                    Some(Input::Revoked),
                ),
                ("a seat outside the set", stranger, keyed, WeDialed, None),
            ] {
                assert_eq!(
                    connection_close(&set, &local, &peer, direction, now_unix()),
                    expected,
                    "{row}"
                );
            }
        }

        type Answer = Pin<Box<dyn Future<Output = Result<(), MeshCallError>>>>;

        fn answer<T: 'static>(rx: oneshot::Receiver<Result<T, MeshCallError>>) -> Answer {
            Box::pin(async move { rx.await.expect("the call is answered").map(|_| ()) })
        }

        /// A seat with its key file loaded, driven by hand, and one peer in its
        /// member list that keeps its key throughout.
        struct Rig {
            core: SupervisorCore,
            events: mpsc::Receiver<Event>,
            tapped: mpsc::UnboundedReceiver<TapEvent>,
            root: MeshRoot,
            id_self: MeshId,
            id_peer: MeshId,
            epoch: u64,
        }

        impl Rig {
            async fn new(id_peer: MeshId) -> Self {
                let (mut core, root, _, _) = serving_core().await;
                let sk = random_secret();
                let id_self = *sk.public().as_bytes();
                let mut alpns: Vec<_> = DIALED.iter().map(|a| a.to_vec()).collect();
                alpns.push(COORD_ALPN.to_vec());
                let hook = AdmissionHook::new(core.authorized.clone());
                let (seat, registrar) = IrohTransport::bind_local(sk, alpns, hook).await.unwrap();
                (core.transport, core.registrar) = (Arc::new(seat), registrar);
                core.local_id = id_self;
                core.capability_key = Some(CapabilityKey::from_seed(&[7u8; 32]));
                let (tx, events) = mpsc::channel(64);
                core.tx = tx;
                let (tap, tapped) = mpsc::unbounded_channel();
                core.tap = Some(tap);
                let mut rig = Self {
                    core,
                    events,
                    tapped,
                    root,
                    id_self,
                    id_peer,
                    epoch: 1,
                };
                rig.install(true);
                rig
            }

            fn list(&self, keyed: bool) -> Vec<u8> {
                let members = [(self.id_self, SELF_UUID), (self.id_peer, TARGET_UUID)];
                let keyless: &[MeshId] = if keyed { &[] } else { &[self.id_self] };
                snapshot_bytes_keyless(&self.root, self.epoch, &members, keyless)
            }

            /// The next member list, with or without this seat's key, through
            /// the production tick: install, sweep, schedule.
            fn install(&mut self, keyed: bool) {
                self.epoch += 1;
                let list = self.list(keyed);
                self.core.on_tick(Some(list), now_unix());
                let installed = self.core.installed.read().unwrap().epoch;
                assert_eq!(installed, self.epoch, "the list installs");
            }

            fn stoa(&mut self) -> Answer {
                let (reply, rx) = oneshot::channel();
                self.core.on_event(Event::StoaCall {
                    peer_device_uuid: TARGET_UUID.into(),
                    grant_payload: vec![1],
                    on_behalf_of: "s".into(),
                    ttl_secs: 60,
                    op: stoa_request::Op::QueryPools(StoaQueryPoolsRequest {}),
                    reply,
                });
                answer(rx)
            }

            fn inference(&mut self) -> Answer {
                let (reply, rx) = oneshot::channel();
                self.core.on_event(Event::InferenceDial {
                    peer_device_uuid: TARGET_UUID.into(),
                    grant_payload: vec![1],
                    on_behalf_of: "s".into(),
                    ttl_secs: 60,
                    reply,
                });
                answer(rx)
            }

            fn ssh(&mut self) -> Answer {
                let (reply, rx) = oneshot::channel();
                self.core.on_event(Event::SshDial {
                    peer_device_uuid: TARGET_UUID.into(),
                    target_service: "ssh".into(),
                    reply,
                });
                answer(rx)
            }

            fn agent(&mut self) -> Answer {
                let (reply, rx) = oneshot::channel();
                self.core.on_event(Event::AgentDial {
                    peer_device_uuid: TARGET_UUID.into(),
                    open: crate::ssh_agent::AgentOpen {
                        correlation_id: "a-test".into(),
                        principal: None,
                    },
                    stale: None,
                    reply,
                });
                answer(rx)
            }

            /// One call of each kind, and a second agent call, which parks
            /// behind the first one's dial.
            fn call_all(&mut self) -> Vec<(&'static str, Answer)> {
                vec![
                    ("stoa", self.stoa()),
                    ("inference", self.inference()),
                    ("ssh", self.ssh()),
                    ("agent", self.agent()),
                    ("agent, parked", self.agent()),
                ]
            }

            /// Run the loop's events until `call` is answered.
            async fn wait(&mut self, at: &str, mut call: Answer) -> Result<(), MeshCallError> {
                tokio::time::timeout(PATIENCE, async {
                    loop {
                        tokio::select! {
                            answer = &mut call => return answer,
                            event = self.events.recv() => {
                                self.core.on_event(event.expect("the core holds a sender"));
                            }
                        }
                    }
                })
                .await
                .unwrap_or_else(|_| panic!("{at}: no answer"))
            }

            /// Every one of them ends unreachable, the answer a caller already
            /// knows.
            async fn all_refused(&mut self, at: &str, calls: Vec<(&'static str, Answer)>) {
                for (kind, call) in calls {
                    let outcome = self.wait(&format!("{at}, {kind}"), call).await;
                    assert!(
                        matches!(outcome, Err(MeshCallError::Unreachable(_))),
                        "{at}, {kind}: {outcome:?}"
                    );
                }
            }
        }

        /// A raw peer that admits anyone and counts each incoming attempt before
        /// its handshake, so neither its own rule nor a refusal after the
        /// handshake can hide one. It says which protocols were asked for.
        struct Counting {
            id: MeshId,
            hints: Vec<SocketAddr>,
            attempts: Arc<AtomicUsize>,
            asked: Arc<Mutex<HashSet<Vec<u8>>>>,
        }

        async fn counting() -> Counting {
            let sk = random_secret();
            let id = *sk.public().as_bytes();
            let mut alpns: Vec<_> = DIALED.iter().map(|a| a.to_vec()).collect();
            alpns.push(COORD_ALPN.to_vec());
            let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
                .secret_key(sk)
                .alpns(alpns)
                .relay_mode(iroh::RelayMode::Disabled)
                .bind_addr((std::net::Ipv4Addr::LOCALHOST, 0))
                .unwrap()
                .bind()
                .await
                .unwrap();
            let hints = endpoint.bound_sockets().into_iter().collect();
            let attempts = Arc::new(AtomicUsize::new(0));
            let asked = Arc::new(Mutex::new(HashSet::new()));
            tokio::spawn({
                let (attempts, asked) = (attempts.clone(), asked.clone());
                async move {
                    while let Some(incoming) = endpoint.accept().await {
                        attempts.fetch_add(1, SeqCst);
                        let asked = asked.clone();
                        tokio::spawn(async move {
                            let Ok(mut accepting) = incoming.accept() else {
                                return;
                            };
                            if let Ok(alpn) = accepting.alpn().await {
                                asked.lock().unwrap().insert(alpn);
                            }
                            if let Ok(conn) = accepting.await {
                                conn.closed().await;
                            }
                        });
                    }
                }
            });
            Counting {
                id,
                hints,
                attempts,
                asked,
            }
        }

        /// Pins 10 and 8: no attempt of a seat without a key reaches a keyed
        /// peer, from any door. A call made after the list installed; one whose
        /// dial was scheduled before it, an agent call parked behind such a dial
        /// and an ssh call that falls back from a failed cached connection
        /// included; and one made after the endpoint was rebound. Presence is
        /// dialed by the tick itself. Coordination still connects, and a list
        /// that gives the key back brings every dial back with no restart.
        #[tokio::test]
        async fn a_seat_without_a_key_dials_nobody_but_for_coordination() {
            let target = counting().await;
            let mut rig = Rig::new(target.id).await;
            rig.core.static_peers = vec![StaticPeer {
                id: target.id,
                relay_url: None,
                hints: target.hints.clone(),
            }];

            // Nothing below is polled before the install: this runtime has one
            // thread, and the test has not waited since.
            let mut scheduled = rig.call_all();
            let failed = StubConn::with_alpn(target.id, SSH_ALPN);
            assert!(
                rig.core
                    .register_stub(Arc::new(failed), Direction::WeDialed)
            );
            scheduled.push(("ssh, from a failed cached connection", rig.ssh()));
            rig.install(false);
            rig.all_refused("scheduled before", scheduled).await;

            let fresh = rig.call_all();
            rig.all_refused("fresh", fresh).await;

            rig.core
                .transport
                .rebind(iroh::RelayMode::Disabled)
                .await
                .unwrap();
            let rebound = rig.call_all();
            rig.all_refused("after a rebind", rebound).await;
            assert_eq!(
                target.attempts.load(SeqCst),
                0,
                "an attempt reached the peer"
            );
            assert!(rig.core.registry.is_empty());

            let transport = rig.core.transport.clone();
            let coordination = tokio::time::timeout(
                PATIENCE,
                transport.dial_coordination(target.id, None, &target.hints),
            )
            .await
            .unwrap()
            .expect("coordination connects");
            assert_eq!(coordination.alpn(), COORD_ALPN);
            assert_eq!(target.attempts.load(SeqCst), 1);

            rig.install(true);
            let _calls = rig.call_all();
            tokio::time::timeout(PATIENCE, async {
                let everything: HashSet<_> = DIALED
                    .iter()
                    .chain([&COORD_ALPN])
                    .map(|a| a.to_vec())
                    .collect();
                while *target.asked.lock().unwrap() != everything {
                    tokio::select! {
                        event = rig.events.recv() => rig.core.on_event(event.unwrap()),
                        () = tokio::time::sleep(Duration::from_millis(1)) => {}
                    }
                }
            })
            .await
            .unwrap_or_else(|_| panic!("asked for: {:?}", target.asked.lock().unwrap()));
        }

        /// Pin 11, every kind of registered connection: the install that empties
        /// this seat's slot closes what it dialed, with the reason of the end
        /// that lost its key on both sides, and leaves what the peer dialed.
        /// Once the key is back, a dialed connection registers again.
        #[tokio::test]
        async fn a_seat_that_loses_its_key_closes_what_it_dialed_and_nothing_else() {
            let peer = *random_secret().public().as_bytes();
            for alpn in DIALED {
                let at = String::from_utf8_lossy(alpn);
                let mut rig = Rig::new(peer).await;
                let dialed = StubConn::with_alpn(peer, alpn);
                let accepted = StubConn::with_alpn(peer, alpn);
                for (conn, direction) in [
                    (&dialed, Direction::WeDialed),
                    (&accepted, Direction::TheyDialed),
                ] {
                    assert!(rig.core.register_stub(Arc::new(conn.clone()), direction));
                }

                rig.install(false);

                assert_eq!(
                    dialed.closes(),
                    vec![(CLOSE_REVOKED, NO_KEY_HERE.to_vec())],
                    "{at}"
                );
                assert!(accepted.closes().is_empty(), "{at}: the peer dialed it");
                let mut reasons = vec![];
                while let Ok(ev) = rig.tapped.try_recv() {
                    if let TapEvent::Closed { reason, .. } = ev {
                        reasons.push(reason);
                    }
                }
                assert_eq!(reasons, ["keyless(local)"], "{at}");
                assert_eq!(rig.core.registry[&peer].len(), 1, "{at}");

                rig.install(true);
                let again = StubConn::with_alpn(peer, alpn);
                assert!(
                    rig.core
                        .register_stub(Arc::new(again.clone()), Direction::WeDialed),
                    "{at}: with the key back"
                );
                assert!(again.closes().is_empty(), "{at}: with the key back");
            }
        }

        /// Pin 11 over real connections: the stoa call in flight ends, the
        /// cached ssh and ssh-agent connections carry no later call, and the
        /// outgoing coordination session and the connection the peer dialed go
        /// on.
        #[tokio::test]
        async fn a_call_after_the_key_is_lost_rides_no_cached_connection() {
            let sk = random_secret();
            let id_peer = *sk.public().as_bytes();
            let mut rig = Rig::new(id_peer).await;
            let mut alpns: Vec<_> = DIALED.iter().map(|a| a.to_vec()).collect();
            alpns.push(COORD_ALPN.to_vec());
            let earlier = set_from(&rig.list(true), &rig.root.root_public_sec1());
            let hook = AdmissionHook::new(Arc::new(RwLock::new(earlier)));
            let (peer, _) = IrohTransport::bind_local(sk, alpns, hook).await.unwrap();
            let peer = Arc::new(peer);
            let hints = peer.bound_sockets();
            let transport = rig.core.transport.clone();

            // Cached as production caches them: dialed, then selected.
            let mut at_peer = vec![];
            for alpn in [SSH_ALPN, crate::SSH_AGENT_ALPN] {
                let (dialed, accepted) =
                    tokio::join!(transport.dial(id_peer, &hints, alpn), peer.accept());
                let conn = Arc::new(dialed.unwrap());
                let (registered, selected) = oneshot::channel();
                rig.core.on_event(if alpn == SSH_ALPN {
                    Event::SshOutbound {
                        conn,
                        stale: None,
                        registered,
                    }
                } else {
                    Event::AgentOutbound {
                        conn,
                        stale: None,
                        registered,
                    }
                });
                assert!(selected.await.unwrap().is_some(), "it registers");
                at_peer.push(accepted.unwrap().into_conn_for_test());
            }
            // Dialed by the peer, and the coordinator client's.
            let seat_hints = transport.bound_sockets();
            let (theirs, accepted) = tokio::join!(
                peer.dial_for_test(rig.id_self, &seat_hints, PRESENCE_ALPN),
                transport.accept()
            );
            let theirs = theirs.unwrap();
            rig.core.on_event(Event::Accepted(accepted.unwrap()));
            let (coordination, _coordinator) = tokio::join!(
                transport.dial_coordination(id_peer, None, &hints),
                peer.accept()
            );
            let coordination = coordination.unwrap();
            // A stoa call the peer holds open.
            rig.core.static_peers = vec![StaticPeer {
                id: id_peer,
                relay_url: None,
                hints,
            }];
            let call = rig.stoa();
            let accepting = tokio::spawn({
                let peer = peer.clone();
                async move {
                    let conn = peer.accept().await.unwrap().into_conn_for_test();
                    let mut stream = conn.accept_stream().await.unwrap();
                    let _: StoaRequest = crate::coord::read_frame(&mut stream).await.unwrap();
                    (conn, stream)
                }
            });
            tokio::time::timeout(PATIENCE, async {
                while !accepting.is_finished() {
                    tokio::select! {
                        event = rig.events.recv() => rig.core.on_event(event.unwrap()),
                        () = tokio::time::sleep(Duration::from_millis(1)) => {}
                    }
                }
            })
            .await
            .expect("the held call reaches the peer");
            let (held, _stream) = accepting.await.unwrap();
            at_peer.push(held);

            rig.install(false);

            let calls = vec![
                ("the call in flight", call),
                ("ssh", rig.ssh()),
                ("agent", rig.agent()),
            ];
            rig.all_refused("after", calls).await;
            for conn in at_peer {
                let at = String::from_utf8_lossy(&conn.alpn()).into_owned();
                let stream = tokio::time::timeout(PATIENCE, conn.accept_stream())
                    .await
                    .unwrap_or_else(|_| panic!("{at}: still open at the peer"));
                assert!(stream.is_err(), "{at}: a later call reached the peer");
                assert_eq!(
                    conn.closed().await,
                    CloseCause::Peer {
                        code: u64::from(CLOSE_REVOKED),
                        reason: NO_KEY_HERE.to_vec(),
                    },
                    "{at}"
                );
            }
            for (at, conn) in [("the peer's", &*theirs), ("coordination", &*coordination)] {
                let mut closed = std::pin::pin!(conn.closed());
                let ended = std::future::poll_fn(|cx| {
                    std::task::Poll::Ready(closed.as_mut().poll(cx).is_ready())
                })
                .await;
                assert!(!ended, "{at} connection goes on");
            }
            let left: Vec<_> = rig.core.registry[&id_peer]
                .iter()
                .map(|c| (c.kind, c.direction))
                .collect();
            assert_eq!(left, [(ConnKind::Presence, Direction::TheyDialed)]);
        }
    }

    /// Coordinator-roles part 1, pins 3 and 6: what a seat does with a
    /// connection whose peer is a member with no capability key.
    mod keyless_peers {
        use super::registration_order::{SELF_UUID, TARGET_UUID, serving_core};
        use super::*;
        use crate::coord::{read_frame, write_frame};
        use crate::stoa::{StoaRefused, StoaRequest, StoaResponse, stoa_response};
        use proxenos_mesh_cert::{CapabilityKey, verify_envelope};

        const OTHER_UUID: &str = "00000000-0000-4000-8000-0000000000a3";

        /// Every kind of connection the registry holds. The outgoing
        /// coordination session is not one: the coordinator client owns it.
        fn registrable() -> Vec<(&'static [u8], Direction)> {
            let mut kinds = vec![(COORD_ALPN, Direction::TheyDialed)];
            for alpn in [
                PRESENCE_ALPN,
                STOA_ALPN,
                INFERENCE_ALPN,
                SSH_ALPN,
                crate::SSH_AGENT_ALPN,
            ] {
                kinds.push((alpn, Direction::TheyDialed));
                kinds.push((alpn, Direction::WeDialed));
            }
            kinds
        }

        /// A core with every service on, a tap, and two keyed peers: the one
        /// whose key the next snapshot drops, and the control that keeps its
        /// own.
        struct Rig {
            core: SupervisorCore,
            tapped: mpsc::UnboundedReceiver<TapEvent>,
            dropped: MeshId,
            kept: MeshId,
            /// The snapshot that empties `dropped`'s slot.
            next: Vec<u8>,
        }

        async fn rig() -> Rig {
            let (mut core, root, id_self, dropped) = serving_core().await;
            let kept = *random_secret().public().as_bytes();
            let members = [
                (id_self, SELF_UUID),
                (dropped, TARGET_UUID),
                (kept, OTHER_UUID),
            ];
            let keyed = snapshot_bytes(&root, 2, &members, &[]);
            assert!(
                core.try_install(&keyed, SnapshotSource::File, now_unix())
                    .installed()
            );
            let (tap, tapped) = mpsc::unbounded_channel();
            core.tap = Some(tap);
            Rig {
                core,
                tapped,
                dropped,
                kept,
                next: snapshot_bytes_keyless(&root, 3, &members, &[dropped]),
            }
        }

        impl Rig {
            /// The reasons `peer`'s connections were logged closed with, and
            /// whether any presence change was reported for it.
            fn reported(&mut self, peer: MeshId) -> (Vec<String>, bool) {
                let (mut reasons, mut presence) = (vec![], false);
                while let Ok(ev) = self.tapped.try_recv() {
                    match ev {
                        TapEvent::Closed { peer: p, reason } if p == peer => reasons.push(reason),
                        TapEvent::Presence { peer: p, .. } if p == peer => presence = true,
                        _ => {}
                    }
                }
                (reasons, presence)
            }
        }

        /// The one decision: membership first, then the key.
        #[test]
        fn the_membership_close_table() {
            let root = MeshRoot::generate();
            let (keyed, keyless, stranger) = ([1u8; 32], [2u8; 32], [3u8; 32]);
            let members = [(keyed, SELF_UUID), (keyless, TARGET_UUID)];
            let set = set_from(
                &snapshot_bytes_keyless(&root, 1, &members, &[keyless]),
                &root.root_public_sec1(),
            );
            let now = now_unix();
            // member_payload's certs last 30 days.
            let lapsed = now + 31 * 86_400;
            let no_key = Input::Keyless {
                end: KeylessEnd::Peer,
            };
            for (row, peer, at, expected) in [
                ("a keyed member", keyed, now, None),
                ("a keyless member", keyless, now, Some(no_key)),
                ("not a member", stranger, now, Some(Input::Revoked)),
                ("a lapsed keyed member", keyed, lapsed, Some(Input::Revoked)),
                (
                    "a lapsed keyless member: membership is asked first",
                    keyless,
                    lapsed,
                    Some(Input::Revoked),
                ),
            ] {
                assert_eq!(membership_close(&set, &peer, at), expected, "{row}");
            }
        }

        /// Pin 3, the connection first: a peer registered while it held a key
        /// loses every connection when a snapshot that drops the key installs,
        /// in both directions, on every protocol. The peer reads code 2
        /// `revoked`; this seat's log names the end. A member that kept its
        /// key keeps the same kind of connection.
        #[tokio::test]
        async fn an_install_that_drops_a_peers_key_closes_its_connections() {
            for (alpn, direction) in registrable() {
                let at = format!("{} {direction}", String::from_utf8_lossy(alpn));
                let mut rig = rig().await;
                let dropped = StubConn::with_alpn(rig.dropped, alpn);
                let kept = StubConn::with_alpn(rig.kept, alpn);
                for conn in [&dropped, &kept] {
                    assert!(
                        rig.core.register_stub(Arc::new(conn.clone()), direction),
                        "{at}"
                    );
                }

                rig.core.on_tick(Some(rig.next.clone()), now_unix());

                assert_eq!(
                    dropped.closes(),
                    vec![(CLOSE_REVOKED, b"revoked".to_vec())],
                    "{at}"
                );
                let (reasons, _) = rig.reported(rig.dropped);
                assert_eq!(reasons, ["keyless(peer)"], "{at}");
                assert!(!rig.core.registry.contains_key(&rig.dropped), "{at}");
                assert!(kept.closes().is_empty(), "{at}: the control");
                assert!(
                    rig.core.registry.contains_key(&rig.kept),
                    "{at}: the control"
                );
            }
        }

        /// Pin 3, the install first: a connection admitted while its peer held
        /// a key, whose registration is delivered after the install that drops
        /// it, is closed by the registration itself. No sweep runs after the
        /// registration here, no task starts, and no presence is reported.
        #[tokio::test]
        async fn a_registration_delivered_after_the_key_was_dropped_is_refused() {
            for (alpn, direction) in registrable() {
                let at = format!("{} {direction}", String::from_utf8_lossy(alpn));
                let mut rig = rig().await;
                assert!(
                    rig.core
                        .try_install(&rig.next, SnapshotSource::File, now_unix())
                        .installed(),
                    "{at}"
                );
                let tasks = rig.core.tasks.len();

                let late = StubConn::with_alpn(rig.dropped, alpn);
                assert!(
                    !rig.core.register_stub(Arc::new(late.clone()), direction),
                    "{at}"
                );
                assert_eq!(
                    late.closes(),
                    vec![(CLOSE_REVOKED, b"revoked".to_vec())],
                    "{at}"
                );
                assert_eq!(rig.core.tasks.len(), tasks, "{at}: a task started");
                assert!(!rig.core.registry.contains_key(&rig.dropped), "{at}");
                assert_eq!(
                    rig.reported(rig.dropped),
                    (vec!["keyless(peer)".to_string()], false),
                    "{at}"
                );

                let kept = StubConn::with_alpn(rig.kept, alpn);
                assert!(
                    rig.core.register_stub(Arc::new(kept.clone()), direction),
                    "{at}: the control"
                );
                assert!(kept.closes().is_empty(), "{at}: the control");
            }
        }

        /// Pin 13. A connection a real handshake admitted under one set, whose
        /// registration is delivered only after the install that drops its
        /// peer's key or the peer itself: no task of it ever runs, on any
        /// protocol, and its peer sees the revoked close. The count is of tasks
        /// that began to run, and it is read once every task has ended, so a
        /// task started early counts even when its connection is closed at
        /// once. The control takes the same path across an install that changes
        /// another member, and every one of its tasks runs.
        #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
        async fn a_candidate_held_across_the_install_starts_no_task() {
            use std::sync::atomic::Ordering::SeqCst;
            #[derive(Clone, Copy, Debug, PartialEq)]
            enum Next {
                KeyDropped,
                Removed,
                AnotherDropped,
            }
            // The tasks of an approved connection: its watcher, and what serves
            // it (presence has two).
            for (alpn, tasks) in [
                (PRESENCE_ALPN, 3),
                (COORD_ALPN, 2),
                (STOA_ALPN, 2),
                (INFERENCE_ALPN, 2),
                (SSH_ALPN, 2),
                (crate::SSH_AGENT_ALPN, 2),
            ] {
                for next in [Next::KeyDropped, Next::Removed, Next::AnotherDropped] {
                    let at = format!("{} {next:?}", String::from_utf8_lossy(alpn));
                    let (mut core, root, _, id_spare) = serving_core().await;
                    let (sk_self, sk_peer) = (random_secret(), random_secret());
                    let (id_self, id_peer) =
                        (*sk_self.public().as_bytes(), *sk_peer.public().as_bytes());
                    let members = [
                        (id_self, SELF_UUID),
                        (id_peer, TARGET_UUID),
                        (id_spare, OTHER_UUID),
                    ];
                    let admitting = snapshot_bytes(&root, 2, &members, &[]);
                    assert!(
                        core.try_install(&admitting, SnapshotSource::File, now_unix())
                            .installed()
                    );
                    // The seat's own endpoint, and the registrar that came with it.
                    let (seat, registrar) = IrohTransport::bind_local(
                        sk_self,
                        vec![alpn.to_vec()],
                        AdmissionHook::new(core.authorized.clone()),
                    )
                    .await
                    .unwrap();
                    core.registrar = registrar;
                    core.local_id = id_self;
                    let peer_set = set_from(&admitting, &root.root_public_sec1());
                    let (peer, _) = IrohTransport::bind_local(
                        sk_peer,
                        vec![alpn.to_vec()],
                        AdmissionHook::new(Arc::new(RwLock::new(peer_set))),
                    )
                    .await
                    .unwrap();

                    let hints = seat.bound_sockets();
                    let (dialed, candidate) = tokio::time::timeout(PATIENCE, async {
                        tokio::join!(peer.dial_for_test(id_self, &hints, alpn), seat.accept())
                    })
                    .await
                    .unwrap_or_else(|_| panic!("{at}: the pair connects"));
                    let (dialed, candidate) = (dialed.unwrap(), candidate.unwrap());

                    let installed = match next {
                        Next::KeyDropped => snapshot_bytes_keyless(&root, 3, &members, &[id_peer]),
                        Next::Removed => snapshot_bytes(&root, 3, &members, &[TARGET_UUID]),
                        Next::AnotherDropped => {
                            snapshot_bytes_keyless(&root, 3, &members, &[id_spare])
                        }
                    };
                    assert!(
                        core.try_install(&installed, SnapshotSource::File, now_unix())
                            .installed(),
                        "{at}"
                    );
                    let started = core.serving_started.clone();
                    assert_eq!(started.load(SeqCst), 0, "{at}: started while it was held");
                    core.on_event(Event::Accepted(candidate));

                    if next == Next::AnotherDropped {
                        tokio::time::timeout(PATIENCE, async {
                            while started.load(SeqCst) < tasks {
                                tokio::time::sleep(Duration::from_millis(1)).await;
                            }
                        })
                        .await
                        .unwrap_or_else(|_| panic!("{at}: the control starts its tasks"));
                        assert!(core.registry.contains_key(&id_peer), "{at}");
                        continue;
                    }
                    let cause = tokio::time::timeout(PATIENCE, dialed.closed())
                        .await
                        .unwrap_or_else(|_| panic!("{at}: still open at its peer"));
                    tokio::time::timeout(PATIENCE, async {
                        while core.tasks.join_next().await.is_some() {}
                    })
                    .await
                    .unwrap_or_else(|_| panic!("{at}: a task outlived its connection"));
                    assert_eq!(started.load(SeqCst), 0, "{at}: a task ran");
                    assert_eq!(
                        cause,
                        CloseCause::Peer {
                            code: u64::from(CLOSE_REVOKED),
                            reason: b"revoked".to_vec(),
                        },
                        "{at}"
                    );
                    assert!(!core.registry.contains_key(&id_peer), "{at}");
                }
            }
        }

        /// Pin 3, the outbound request in flight: a stoa call its target holds
        /// open ends when the calling seat installs a snapshot that drops the
        /// target's key. The target keeps the earlier snapshot, so it cannot
        /// be the one that closes.
        #[tokio::test]
        async fn a_held_outbound_stoa_call_ends_when_its_target_loses_its_key() {
            let dir = custody_tempdir();
            let id_seat = load_or_create_transport_key(&dir.path().join("mesh/transport.key"))
                .unwrap()
                .endpoint_id();
            let sk_target = random_secret();
            let id_target = *sk_target.public().as_bytes();
            let root = MeshRoot::generate();
            let members = [(id_seat, SELF_UUID), (id_target, TARGET_UUID)];
            let keyed = snapshot_bytes(&root, 1, &members, &[]);
            let paths = write_paths(dir.path(), &root, &keyed);
            // Stoa alone: the seat's presence dials find no protocol here, so
            // the call's connection is the only one between the two.
            let target = IrohTransport::bind_local(
                sk_target,
                vec![STOA_ALPN.to_vec()],
                AdmissionHook::new(Arc::new(RwLock::new(set_from(
                    &keyed,
                    &root.root_public_sec1(),
                )))),
            )
            .await
            .unwrap()
            .0;
            let static_target = StaticPeer {
                id: id_target,
                relay_url: None,
                hints: target.bound_sockets(),
            };
            let (mut tap, mut sup) =
                start_tapped(config(&paths, inert_keepalive(), vec![static_target])).await;
            // The mint needs a key; nothing verifies the envelope here.
            sup.core.capability_key = Some(CapabilityKey::from_seed(&[7u8; 32]));
            let client = sup.stoa_client();
            let token = CancellationToken::new();
            let run = tokio::spawn(sup.run(token.clone()));

            let call = tokio::spawn(async move {
                client
                    .query_peer_audit(
                        TARGET_UUID.into(),
                        vec![1],
                        "00000000-0000-0000-0000-000000000000".into(),
                        proxenos_proto::ipc::QueryAuditLogRequest {
                            since_sequence: None,
                            limit: 1,
                            event_kind_filter: String::new(),
                        },
                    )
                    .await
            });
            let (conn, _held) = tokio::time::timeout(PATIENCE, async {
                let conn = target.accept().await.unwrap().into_conn_for_test();
                let mut stream = conn.accept_stream().await.unwrap();
                let _: StoaRequest = read_frame(&mut stream).await.unwrap();
                (conn, stream)
            })
            .await
            .expect("the request reaches the target");

            let dropped = snapshot_bytes_keyless(&root, 2, &members, &[id_target]);
            std::fs::write(&paths.snapshot, &dropped).unwrap();

            let cause = tokio::time::timeout(PATIENCE, conn.closed())
                .await
                .expect("the install ends the held call's connection");
            assert_eq!(
                cause,
                CloseCause::Peer {
                    code: u64::from(CLOSE_REVOKED),
                    reason: b"revoked".to_vec(),
                }
            );
            let outcome = tokio::time::timeout(PATIENCE, call).await.unwrap().unwrap();
            assert!(
                matches!(outcome, Err(MeshCallError::Unreachable(_))),
                "{:?}",
                outcome.err()
            );
            let closed = await_tap(
                &mut tap,
                "the call's conn_closed",
                |e| matches!(e, TapEvent::Closed { peer, .. } if *peer == id_target),
            )
            .await;
            assert_eq!(
                closed,
                TapEvent::Closed {
                    peer: id_target,
                    reason: "keyless(peer)".into(),
                }
            );
            token.cancel();
            run.await.unwrap();
        }

        /// Verifies each request's envelope against the set it is handed, and
        /// records who carried it and whether it verified.
        struct Verifying {
            local: MeshId,
            seen: std::sync::Mutex<Vec<(MeshId, bool)>>,
        }

        #[async_trait::async_trait]
        impl StoaHandler for Verifying {
            async fn handle(
                &self,
                peer: MeshId,
                set: AuthorizedSet,
                request: StoaRequest,
            ) -> StoaResponse {
                let envelope = request.envelope.expect("every request here carries one");
                let verified = verify_envelope(&envelope, &self.local, &set, now_unix()).is_ok();
                self.seen.lock().unwrap().push((peer, verified));
                StoaResponse {
                    body: Some(stoa_response::Body::Refused(StoaRefused {
                        reason: "seen".into(),
                    })),
                }
            }
        }

        /// Pin 6: a keyless member that carries a keyed member's valid
        /// envelope is refused at admission. Its connection never reaches the
        /// seat's registry and its request never reaches the handler. The
        /// control is the keyed member carrying the same envelope: the handler
        /// gets it and it verifies, so no other check hides the refusal.
        #[tokio::test]
        async fn a_keyless_carrier_of_a_keyed_members_envelope_is_never_served() {
            let dir = custody_tempdir();
            let id_seat = load_or_create_transport_key(&dir.path().join("mesh/transport.key"))
                .unwrap()
                .endpoint_id();
            let (sk_keyless, sk_keyed) = (random_secret(), random_secret());
            let id_keyless = *sk_keyless.public().as_bytes();
            let id_keyed = *sk_keyed.public().as_bytes();
            let issuer = CapabilityKey::from_seed(&[9u8; 32]);
            let root = MeshRoot::generate();
            let members = [
                (id_seat, SELF_UUID),
                (id_keyless, TARGET_UUID),
                (id_keyed, OTHER_UUID),
            ];
            let certs: Vec<_> = members
                .iter()
                .map(|(id, dev)| {
                    let mut payload = member_payload(*id, dev);
                    if *id == id_keyless {
                        payload.capability_pubkey = vec![];
                    } else if *id == id_keyed {
                        payload.capability_pubkey = issuer.public_bytes().to_vec();
                    }
                    root.mint(payload).unwrap()
                })
                .collect();
            let installed = root.sign_snapshot(2, &certs, &[]).unwrap().encode_to_vec();
            let paths = write_paths(dir.path(), &root, &installed);
            let handler = Arc::new(Verifying {
                local: id_seat,
                seen: std::sync::Mutex::new(vec![]),
            });
            let mut cfg = config(&paths, inert_keepalive(), vec![]);
            cfg.stoa_handler = Some(handler.clone());
            let (mut tap, sup) = start_tapped(cfg).await;
            let hints = sup.bound_sockets();
            let token = CancellationToken::new();
            let run = tokio::spawn(sup.run(token.clone()));

            let now = now_unix();
            let request = StoaRequest {
                envelope: Some(
                    mint_envelope(
                        &issuer,
                        CapabilityEnvelopePayload {
                            format_version: 0, // stamped by mint
                            grant_payload: vec![1],
                            issuer_device_uuid: OTHER_UUID.into(),
                            audience_device_uuid: SELF_UUID.into(),
                            issued_at_unix: now,
                            expires_at_unix: now + 60,
                            on_behalf_of_session: "00000000-0000-0000-0000-000000000000".into(),
                        },
                    )
                    .unwrap(),
                ),
                op: None,
            };
            // Both dialers hold the earlier set, in which all three are keyed,
            // so neither's own hook refuses its dial.
            let earlier = set_from(
                &snapshot_bytes(&root, 1, &members, &[]),
                &root.root_public_sec1(),
            );
            let bind = async |sk| {
                IrohTransport::bind_local(
                    sk,
                    vec![PRESENCE_ALPN.to_vec()],
                    AdmissionHook::new(Arc::new(RwLock::new(earlier.clone()))),
                )
                .await
                .unwrap()
                .0
            };

            let keyless = bind(sk_keyless).await;
            let reason = proxenos_ipc::KEYLESS_PEER_REASON;
            match tokio::time::timeout(PATIENCE, keyless.dial_for_test(id_seat, &hints, STOA_ALPN))
                .await
                .expect("the keyless carrier's dial hung")
            {
                // A refusal can surface as the dial's own error; it must still
                // be this one.
                Err(e) => {
                    let text = format!("{e:?}");
                    assert!(
                        text.contains(std::str::from_utf8(reason).unwrap()),
                        "refused otherwise: {text}"
                    );
                }
                Ok(conn) => {
                    // The carrier tries: these fail once the refusal lands.
                    if let Ok(mut stream) = conn.open_stream().await {
                        let _ = write_frame(&mut stream, &request).await;
                    }
                    let cause = tokio::time::timeout(PATIENCE, conn.closed())
                        .await
                        .expect("the seat admitted a keyless carrier");
                    assert_eq!(
                        cause,
                        CloseCause::Peer {
                            code: u64::from(crate::CLOSE_ADMISSION_REJECT),
                            reason: reason.to_vec(),
                        }
                    );
                }
            }

            let keyed = bind(sk_keyed).await;
            let conn =
                tokio::time::timeout(PATIENCE, keyed.dial_for_test(id_seat, &hints, STOA_ALPN))
                    .await
                    .expect("the keyed carrier's dial hung")
                    .expect("a keyed member is admitted");
            let mut stream = conn.open_stream().await.unwrap();
            write_frame(&mut stream, &request).await.unwrap();
            let _: StoaResponse = tokio::time::timeout(PATIENCE, read_frame(&mut stream))
                .await
                .expect("the keyed carrier's answer")
                .unwrap();

            assert_eq!(
                *handler.seen.lock().unwrap(),
                [(id_keyed, true)],
                "the keyed carrier's request alone, and its envelope verifies"
            );
            token.cancel();
            run.await.unwrap();
            while let Ok(ev) = tap.try_recv() {
                assert!(
                    !matches!(ev, TapEvent::Registered { peer, .. } if peer == id_keyless),
                    "the keyless carrier's connection reached the registry"
                );
            }
        }
    }

    /// Coordinator-roles part 1, pin 14: the carrier check at each request and
    /// each independent send (`crate::carrier`), through the serving tasks the
    /// supervisor itself starts. A connection registers while its peer is keyed
    /// (epoch 2), the next set lands by the installed set's own write lock
    /// (epoch 3), and no sweep runs, so nothing but the check can refuse. The
    /// handlers refuse nothing on their own account: each records the call and
    /// answers.
    mod carrier_check {
        use super::registration_order::{SELF_UUID, TARGET_UUID, serving_core};
        use super::*;
        use crate::coord::{
            CoordRequest, DirectoryPublish, DirectoryQuery, FetchRequest, NodeAddr, Notify,
            PublishRequest, coord_request,
        };
        use crate::inference::{
            InfChunk, InfEnd, InfFrame, InfHeader, InferenceOutcome, inf_frame,
        };
        use crate::keepalive::{FRAME_LEN, Frame, decode, encode};
        use crate::ssh::{SshAdmission, SshHandler, SshOpen, SshOpenFrame, SshStreamClosed};
        use crate::ssh_agent::{
            AgentFrame, AgentKeySink, AgentOpen, AgentOpenFrame, AgentOpenVerdict, AgentOutcome,
            AgentPeerSlots, AgentRequest, AgentSession, AgentStreamEnd, AttestedPrincipalProto,
            SshAgentHandler, agent_frame,
        };
        use crate::stoa::{StoaRefused, StoaRequest, StoaResponse, stoa_response};
        use proxenos_mesh_cert::{
            CapabilityEnvelope, CapabilityEnvelopePayload, CapabilityKey, mint_envelope,
            verify_envelope,
        };
        use std::pin::Pin;
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        use std::task::{Context, Poll};
        use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
        use tokio::io::{DuplexStream, ReadBuf};

        const SPARE_UUID: &str = "00000000-0000-4000-8000-0000000000a4";
        const ISSUER_UUID: &str = "00000000-0000-4000-8000-0000000000a5";
        /// What every handler here answers.
        const COUNTED: &str = "counted";

        /// What the set at epoch 3 does.
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum Next {
            /// The carrier stays a member and loses its key.
            KeyDropped,
            /// The carrier leaves the set.
            Removed,
            /// The carrier's certificate is past its expiry.
            Lapsed,
            /// The control: another member loses its key. The carrier is
            /// admitted with the same timing, and its handler sees epoch 3.
            SpareDropped,
        }
        const EVERY: [Next; 4] = [
            Next::KeyDropped,
            Next::Removed,
            Next::Lapsed,
            Next::SpareDropped,
        ];

        /// One end of an in-memory stream that counts what the serving side
        /// has read, so a test knows when it holds a whole request.
        struct Tapped {
            inner: DuplexStream,
            read: Arc<AtomicUsize>,
        }

        impl AsyncRead for Tapped {
            fn poll_read(
                mut self: Pin<&mut Self>,
                cx: &mut Context<'_>,
                buf: &mut ReadBuf<'_>,
            ) -> Poll<std::io::Result<()>> {
                let before = buf.filled().len();
                let polled = Pin::new(&mut self.inner).poll_read(cx, buf);
                self.read.fetch_add(buf.filled().len() - before, SeqCst);
                polled
            }
        }

        impl AsyncWrite for Tapped {
            fn poll_write(
                mut self: Pin<&mut Self>,
                cx: &mut Context<'_>,
                buf: &[u8],
            ) -> Poll<std::io::Result<usize>> {
                Pin::new(&mut self.inner).poll_write(cx, buf)
            }
            fn poll_flush(
                mut self: Pin<&mut Self>,
                cx: &mut Context<'_>,
            ) -> Poll<std::io::Result<()>> {
                Pin::new(&mut self.inner).poll_flush(cx)
            }
            fn poll_shutdown(
                mut self: Pin<&mut Self>,
                cx: &mut Context<'_>,
            ) -> Poll<std::io::Result<()>> {
                Pin::new(&mut self.inner).poll_shutdown(cx)
            }
        }

        impl MeshStream for Tapped {
            fn reset(&mut self) {}
        }

        /// A connection whose peer is the test: it accepts the streams the test
        /// opens, hands the test the ones the seat opens, and records closes.
        struct PeerConn {
            peer: MeshId,
            alpn: Vec<u8>,
            incoming: tokio::sync::Mutex<mpsc::UnboundedReceiver<Tapped>>,
            opened: mpsc::UnboundedSender<DuplexStream>,
            /// One permit per stream the seat may open; an open waits for one.
            may_open: tokio::sync::Semaphore,
            opening: AtomicUsize,
            closes: std::sync::Mutex<CloseRecord>,
        }

        #[async_trait::async_trait]
        impl MeshConn for PeerConn {
            fn peer_id(&self) -> MeshId {
                self.peer
            }
            fn alpn(&self) -> Vec<u8> {
                self.alpn.clone()
            }
            fn path(&self) -> PathMetrics {
                PathMetrics::default()
            }
            fn rx_datagrams(&self) -> u64 {
                0
            }
            async fn open_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
                self.opening.fetch_add(1, SeqCst);
                self.may_open.acquire().await.unwrap().forget();
                let (ours, theirs) = tokio::io::duplex(1 << 16);
                let _ = self.opened.send(theirs);
                Ok(Box::new(PlainMeshStream::new(ours)))
            }
            async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
                match self.incoming.lock().await.recv().await {
                    Some(stream) => Ok(Box::new(stream)),
                    None => Err(MeshError::Stream("the test is over".into())),
                }
            }
            fn close(&self, code: u32, reason: &[u8]) {
                self.closes.lock().unwrap().push((code, reason.to_vec()));
            }
            async fn closed(&self) -> CloseCause {
                std::future::pending().await
            }
        }

        /// What the handlers saw: the epoch they were handed, and whether the
        /// envelope of the request verified against that set.
        #[derive(Default)]
        struct Seen {
            epochs: Vec<u64>,
            envelopes: Vec<bool>,
            requests: Vec<Vec<u8>>,
            ended: Vec<(AgentStreamEnd, u64)>,
        }

        /// Every handler a seat has, answering [`COUNTED`] to whatever reaches
        /// it. `hold` names the request that waits for a permit first.
        #[derive(Clone)]
        struct Counting {
            local: MeshId,
            peer: MeshId,
            seen: Arc<std::sync::Mutex<Seen>>,
            hold: Arc<tokio::sync::Semaphore>,
        }

        impl Counting {
            fn record(&self, peer: MeshId, set: &AuthorizedSet, by: Option<CapabilityEnvelope>) {
                assert_eq!(peer, self.peer, "the handler is told the connection's peer");
                let mut seen = self.seen.lock().unwrap();
                seen.epochs.push(set.epoch());
                if let Some(by) = by {
                    let ok = verify_envelope(&by, &self.local, set, now_unix()).is_ok();
                    seen.envelopes.push(ok);
                }
            }
            async fn held(&self) {
                self.hold.acquire().await.unwrap().forget();
            }
        }

        #[async_trait::async_trait]
        impl StoaHandler for Counting {
            async fn handle(
                &self,
                peer: MeshId,
                set: AuthorizedSet,
                request: StoaRequest,
            ) -> StoaResponse {
                self.record(peer, &set, request.envelope);
                self.held().await;
                StoaResponse {
                    body: Some(stoa_response::Body::Refused(StoaRefused {
                        reason: COUNTED.into(),
                    })),
                }
            }
        }

        #[async_trait::async_trait]
        impl InferenceHandler for Counting {
            async fn refused(
                &self,
                _peer: MeshId,
                _header: &crate::inference::InfHeader,
                reason: &'static str,
            ) {
                panic!("refused {reason}");
            }

            async fn admit(
                &self,
                peer: MeshId,
                _set: AuthorizedSet,
                _header: &InfHeader,
            ) -> Result<(), String> {
                assert_eq!(peer, self.peer, "the handler is told the connection's peer");
                Ok(())
            }

            async fn serve(
                &self,
                peer: MeshId,
                set: AuthorizedSet,
                header: InfHeader,
                _body: crate::inference::RequestBody,
            ) -> InferenceOutcome {
                self.record(peer, &set, header.envelope);
                InferenceOutcome::Refused {
                    reason: COUNTED.into(),
                }
            }
        }

        #[async_trait::async_trait]
        impl SshHandler for Counting {
            async fn admit(
                &self,
                peer: MeshId,
                set: AuthorizedSet,
                _open: SshOpen,
            ) -> SshAdmission {
                self.record(peer, &set, None);
                SshAdmission::Refused {
                    reason: COUNTED.into(),
                }
            }
            fn retains(&self, _: MeshId, _: &AuthorizedSet, _: &str, _: u64) -> bool {
                true
            }
            async fn destination_confirmed(&self, _: MeshId, _: SocketAddr, _: SocketAddr) -> bool {
                true
            }
            fn stream_closed(&self, _: MeshId, _: SshStreamClosed) {}
        }

        /// An agent handler that refuses every open it is asked about.
        struct RefusingAgent(Counting);

        #[async_trait::async_trait]
        impl SshAgentHandler for RefusingAgent {
            async fn open(
                &self,
                peer: MeshId,
                set: AuthorizedSet,
                _open: AgentOpen,
            ) -> AgentOpenVerdict {
                self.0.record(peer, &set, None);
                AgentOpenVerdict::Refused {
                    reason: COUNTED.into(),
                }
            }
            fn retains_key(&self, _: MeshId, _: &AuthorizedSet, _: &str, _: u64) -> bool {
                true
            }
        }

        /// An agent handler that accepts, and whose sessions wait for a permit
        /// before each reply.
        struct AcceptingAgent(Counting);

        #[async_trait::async_trait]
        impl SshAgentHandler for AcceptingAgent {
            async fn open(
                &self,
                _peer: MeshId,
                _set: AuthorizedSet,
                _open: AgentOpen,
            ) -> AgentOpenVerdict {
                AgentOpenVerdict::Accepted(Box::new(self.0.clone()))
            }
            fn retains_key(&self, _: MeshId, _: &AuthorizedSet, _: &str, _: u64) -> bool {
                true
            }
        }

        #[async_trait::async_trait]
        impl AgentSession for Counting {
            async fn request(
                &mut self,
                peer: MeshId,
                set: AuthorizedSet,
                message: zeroize::Zeroizing<Vec<u8>>,
                _keys: &dyn AgentKeySink,
            ) -> AgentOutcome {
                self.record(peer, &set, None);
                self.seen.lock().unwrap().requests.push(message.to_vec());
                self.held().await;
                AgentOutcome::Reply(COUNTED.as_bytes().to_vec().into())
            }
            async fn ended(self: Box<Self>, end: AgentStreamEnd, requests: u64) {
                self.seen.lock().unwrap().ended.push((end, requests));
            }
        }

        /// Wait for `what`, polling: the timers here only bound a failure.
        async fn until(what: &str, mut ready: impl FnMut() -> bool) {
            tokio::time::timeout(PATIENCE, async {
                while !ready() {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            })
            .await
            .unwrap_or_else(|_| panic!("never happened: {what}"));
        }

        fn frame<M: Message>(message: &M) -> Vec<u8> {
            let body = message.encode_to_vec();
            let mut out = u32::try_from(body.len()).unwrap().to_be_bytes().to_vec();
            out.extend_from_slice(&body);
            out
        }

        /// The peer's end of a stream it opened.
        struct PeerStream {
            io: DuplexStream,
            read: Arc<AtomicUsize>,
            sent: usize,
        }

        impl PeerStream {
            /// Write `bytes` and wait until the serving task has read them all.
            async fn deliver(&mut self, bytes: &[u8]) {
                self.io.write_all(bytes).await.unwrap();
                self.sent += bytes.len();
                let (read, sent) = (self.read.clone(), self.sent);
                until("the serving task reads what was sent", || {
                    read.load(SeqCst) == sent
                })
                .await;
            }
            async fn next<M: Message + Default>(&mut self) -> M {
                tokio::time::timeout(PATIENCE, crate::coord::read_frame(&mut self.io))
                    .await
                    .expect("an answer")
                    .unwrap()
            }
            async fn ping_frame(&mut self) -> Frame {
                let mut buf = [0u8; FRAME_LEN];
                tokio::time::timeout(PATIENCE, self.io.read_exact(&mut buf))
                    .await
                    .expect("a presence frame")
                    .unwrap();
                decode(&buf).unwrap()
            }
            /// Everything else the seat sends, up to the stream's end.
            async fn rest(mut self) -> Vec<u8> {
                let mut bytes = Vec::new();
                tokio::time::timeout(PATIENCE, self.io.read_to_end(&mut bytes))
                    .await
                    .expect("the seat ends the stream")
                    .unwrap();
                bytes
            }
        }

        /// The next set's install, stopped at its write lock: nothing can read
        /// the set until `publish`.
        struct HeldInstall {
            go: std::sync::mpsc::Sender<()>,
            thread: std::thread::JoinHandle<()>,
        }

        impl HeldInstall {
            fn publish(self) {
                self.go.send(()).unwrap();
                self.thread.join().unwrap();
            }
        }

        struct Rig {
            core: SupervisorCore,
            root: MeshRoot,
            issuer: CapabilityKey,
            /// This seat, the carrier, a spare member and the envelopes'
            /// issuer, in that order.
            ids: [MeshId; 4],
            handlers: Counting,
            conn: Arc<PeerConn>,
            streams: mpsc::UnboundedSender<Tapped>,
            opened: mpsc::UnboundedReceiver<DuplexStream>,
            events: Option<mpsc::Receiver<Event>>,
            /// `Publish` requests that reached the supervisor's loop.
            publishes: Arc<AtomicUsize>,
        }

        impl Rig {
            /// Everything configured and the epoch-2 set installed; nothing is
            /// registered yet.
            async fn new(alpn: &[u8]) -> Self {
                let (mut core, root, id_self, id_peer) = serving_core().await;
                let ids = [
                    id_self,
                    id_peer,
                    *random_secret().public().as_bytes(),
                    *random_secret().public().as_bytes(),
                ];
                let handlers = Counting {
                    local: id_self,
                    peer: id_peer,
                    seen: Arc::default(),
                    hold: Arc::new(tokio::sync::Semaphore::new(1000)),
                };
                core.stoa_handler = serve(Arc::new(handlers.clone()));
                core.inference_handler = serve(Arc::new(handlers.clone()));
                core.ssh_handler = serve(Arc::new(handlers.clone()));
                core.ssh_agent_handler = serve(Arc::new(RefusingAgent(handlers.clone())));
                // `det_core` drops its receiver; the presence tasks end on
                // their first report without one.
                let (tx, events) = mpsc::channel(1);
                core.tx = tx;
                let (streams, incoming) = mpsc::unbounded_channel();
                let (opened_tx, opened) = mpsc::unbounded_channel();
                let conn = Arc::new(PeerConn {
                    peer: id_peer,
                    alpn: alpn.to_vec(),
                    incoming: tokio::sync::Mutex::new(incoming),
                    opened: opened_tx,
                    may_open: tokio::sync::Semaphore::new(0),
                    opening: AtomicUsize::new(0),
                    closes: std::sync::Mutex::default(),
                });
                let mut rig = Self {
                    core,
                    root,
                    issuer: CapabilityKey::from_seed(&[9u8; 32]),
                    ids,
                    handlers,
                    conn,
                    streams,
                    opened,
                    events: Some(events),
                    publishes: Arc::default(),
                };
                let first = rig.snapshot(2, None);
                assert!(
                    rig.core
                        .try_install(&first, SnapshotSource::File, now_unix())
                        .installed()
                );
                rig
            }

            /// The encoded snapshot at `epoch`, with every member keyed but
            /// for what `next` does.
            fn snapshot(&self, epoch: u64, next: Option<Next>) -> Vec<u8> {
                let [local, peer, spare, issuer] = self.ids;
                let certs: Vec<_> = [
                    (local, SELF_UUID),
                    (peer, TARGET_UUID),
                    (spare, SPARE_UUID),
                    (issuer, ISSUER_UUID),
                ]
                .into_iter()
                .filter(|(id, _)| !(*id == peer && next == Some(Next::Removed)))
                .map(|(id, device)| {
                    let mut cert = member_payload(id, device);
                    if id == issuer {
                        cert.capability_pubkey = self.issuer.public_bytes().to_vec();
                    }
                    if (id == peer && next == Some(Next::KeyDropped))
                        || (id == spare && next == Some(Next::SpareDropped))
                    {
                        cert.capability_pubkey = vec![];
                    }
                    if id == peer && next == Some(Next::Lapsed) {
                        cert.not_after_unix = now_unix() - 60;
                    }
                    self.root.mint(cert).unwrap()
                })
                .collect();
                self.root
                    .sign_snapshot(epoch, &certs, &[])
                    .unwrap()
                    .encode_to_vec()
            }

            /// Stop the install of `next` at its write lock. The test writes the
            /// handle the supervisor alone writes elsewhere, because what is
            /// under test is the order against that write. A lapse needs no
            /// install in life; here it is a set verified while the
            /// certificate was still good.
            fn hold_install(&self, epoch: u64, next: Next) -> HeldInstall {
                let verified_at = match next {
                    Next::Lapsed => now_unix() - 3600,
                    _ => now_unix(),
                };
                let set = AuthorizedSet::from_snapshot(
                    &SignedSnapshot::decode(self.snapshot(epoch, Some(next)).as_slice()).unwrap(),
                    &self.root.root_public_sec1(),
                    verified_at,
                    VerifierPolicy::AllowDevSoftware,
                )
                .unwrap();
                let authorized = self.core.authorized.clone();
                let (locked_tx, locked) = std::sync::mpsc::channel();
                let (go, gone) = std::sync::mpsc::channel();
                let thread = std::thread::spawn(move || {
                    let mut installed = authorized.write().unwrap();
                    locked_tx.send(()).unwrap();
                    gone.recv().unwrap();
                    *installed = set;
                });
                locked.recv().unwrap();
                HeldInstall { go, thread }
            }

            /// Register the connection, and drain the supervisor's channel
            /// unless the test took it.
            fn register(&mut self) {
                if let Some(mut events) = self.events.take() {
                    let publishes = self.publishes.clone();
                    tokio::spawn(async move {
                        while let Some(event) = events.recv().await {
                            if let Event::InboundPublish { .. } = event {
                                publishes.fetch_add(1, SeqCst);
                            }
                        }
                    });
                }
                assert!(
                    self.core
                        .register_stub(self.conn.clone(), Direction::TheyDialed)
                );
            }

            fn open(&self) -> PeerStream {
                let (io, theirs) = tokio::io::duplex(1 << 20);
                let read = Arc::new(AtomicUsize::new(0));
                let stream = Tapped {
                    inner: theirs,
                    read: read.clone(),
                };
                assert!(self.streams.send(stream).is_ok(), "the rig's connection");
                PeerStream { io, read, sent: 0 }
            }

            /// One whole request on a stream of its own, and the answer.
            async fn ask(&self, request: &[u8]) -> Vec<u8> {
                let mut stream = self.open();
                stream.deliver(request).await;
                stream.rest().await
            }

            /// One request held across an install: the serving task is inside
            /// its read of the last byte when the install takes the lock, and
            /// holds the whole request when the set is published.
            async fn ask_across(&self, request: &[u8], epoch: u64, next: Next) -> Vec<u8> {
                let (last, head) = request.split_last().unwrap();
                let mut stream = self.open();
                stream.deliver(head).await;
                let install = self.hold_install(epoch, next);
                stream.deliver(&[*last]).await;
                install.publish();
                stream.rest().await
            }

            /// Handler calls, and publishes that reached the loop.
            fn ran(&self) -> usize {
                self.handlers.seen.lock().unwrap().epochs.len() + self.publishes.load(SeqCst)
            }

            fn closes(&self) -> CloseRecord {
                self.conn.closes.lock().unwrap().clone()
            }

            /// An envelope the issuer, still keyed in every set here, minted
            /// for this seat: never the reason a carrier is refused.
            fn envelope(&self) -> CapabilityEnvelope {
                let now = now_unix();
                mint_envelope(
                    &self.issuer,
                    CapabilityEnvelopePayload {
                        format_version: 0, // stamped by mint
                        grant_payload: vec![1],
                        issuer_device_uuid: ISSUER_UUID.into(),
                        audience_device_uuid: SELF_UUID.into(),
                        issued_at_unix: now,
                        expires_at_unix: now + 60,
                        on_behalf_of_session: "00000000-0000-0000-0000-000000000000".into(),
                    },
                )
                .unwrap()
            }

            fn stoa_request(&self) -> Vec<u8> {
                frame(&StoaRequest {
                    envelope: Some(self.envelope()),
                    op: None,
                })
            }

            fn inference_request(&self) -> Vec<u8> {
                inference_frames([
                    inf_frame::Body::Header(InfHeader {
                        envelope: Some(self.envelope()),
                        ..Default::default()
                    }),
                    inf_frame::Body::Chunk(InfChunk {
                        data: b"{}".to_vec(),
                    }),
                    inf_frame::Body::End(InfEnd {}),
                ])
            }
        }

        fn inference_frames<const N: usize>(bodies: [inf_frame::Body; N]) -> Vec<u8> {
            bodies
                .into_iter()
                .flat_map(|body| frame(&InfFrame { body: Some(body) }))
                .collect()
        }

        fn coord(body: coord_request::Body) -> Vec<u8> {
            frame(&CoordRequest { body: Some(body) })
        }

        fn ssh_open() -> Vec<u8> {
            frame(&SshOpenFrame {
                target_service: "ssh".into(),
            })
        }

        fn agent_open() -> Vec<u8> {
            frame(&AgentOpenFrame {
                correlation_id: "3f2504e0-4f89-41d3-9a0c-0305e82c3301".into(),
                principal: Some(AttestedPrincipalProto {
                    sandbox_id: "00000000-0000-4000-8000-0000000005b0".into(),
                    recipe_content_hash: "0123456789abcdef".repeat(4),
                }),
            })
        }

        fn agent_request(message: &[u8]) -> Vec<u8> {
            frame(&AgentFrame {
                body: Some(agent_frame::Body::Request(AgentRequest {
                    message: message.to_vec(),
                })),
            })
        }

        /// Whether `answer` holds `word`; an empty word asks for any answer.
        fn says(answer: &[u8], word: &str) -> bool {
            match word.len() {
                0 => !answer.is_empty(),
                n => answer.windows(n).any(|w| w == word.as_bytes()),
            }
        }

        /// One row of the incoming table: the same request, held across each
        /// install. A carrier the new set refuses gets no byte and runs
        /// nothing; the control gets `word` after `runs` calls, judged against
        /// the new set. The connection is left to the sweep.
        async fn held_row(
            alpn: &[u8],
            request: impl Fn(&Rig) -> Vec<u8>,
            prepare: impl Fn(&mut Rig),
            word: &str,
            runs: usize,
        ) {
            let mut got = vec![];
            for next in EVERY {
                let mut rig = Rig::new(alpn).await;
                prepare(&mut rig);
                rig.register();
                let request = request(&rig);
                let answer = rig.ask_across(&request, 3, next).await;
                assert!(rig.closes().is_empty(), "{next:?}: closing is the sweep's");
                {
                    let seen = rig.handlers.seen.lock().unwrap();
                    assert!(seen.epochs.iter().all(|e| *e == 3), "{next:?}: a stale set");
                    assert!(seen.envelopes.iter().all(|ok| *ok), "{next:?}");
                }
                got.push((next, rig.ran(), answer.len().min(1), says(&answer, word)));
            }
            assert_eq!(
                got,
                [
                    (Next::KeyDropped, 0, 0, false),
                    (Next::Removed, 0, 0, false),
                    (Next::Lapsed, 0, 0, false),
                    (Next::SpareDropped, runs, 1, true),
                ],
                "(the install, calls that ran, whether anything was answered, the expected answer)"
            );
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
        async fn a_held_stoa_request_is_judged_by_the_set_just_installed() {
            held_row(STOA_ALPN, Rig::stoa_request, |_| {}, COUNTED, 1).await;
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
        async fn a_held_inference_request_is_judged_by_the_set_just_installed() {
            held_row(INFERENCE_ALPN, Rig::inference_request, |_| {}, COUNTED, 1).await;
        }

        /// The three malformed shapes: no header first, a second header, and a
        /// body over the cap.
        #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
        async fn a_held_malformed_inference_request_is_not_answered() {
            let header = || inf_frame::Body::Header(InfHeader::default());
            let no_header = inference_frames([inf_frame::Body::End(InfEnd {})]);
            let two_headers = inference_frames([header(), header()]);
            let mut over_cap = inference_frames([header()]);
            let chunk = inference_frames([inf_frame::Body::Chunk(InfChunk {
                data: vec![0; 1024 * 1024],
            })]);
            let chunks = proxenos_types::MAX_REQUEST_BODY_BYTES / (1024 * 1024) + 1;
            over_cap.extend(chunk.repeat(chunks));
            for request in [no_header, two_headers, over_cap] {
                held_row(INFERENCE_ALPN, |_| request.clone(), |_| {}, "malformed", 0).await;
            }
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
        async fn a_held_ssh_stream_is_judged_by_the_set_just_installed() {
            held_row(SSH_ALPN, |_| ssh_open(), |_| {}, COUNTED, 1).await;
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
        async fn a_held_agent_open_is_judged_by_the_set_just_installed() {
            held_row(crate::SSH_AGENT_ALPN, |_| agent_open(), |_| {}, COUNTED, 1).await;
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
        async fn a_held_malformed_agent_open_is_not_answered() {
            let malformed = frame(&AgentOpenFrame {
                correlation_id: "not a uuid".into(),
                principal: None,
            });
            held_row(
                crate::SSH_AGENT_ALPN,
                |_| malformed.clone(),
                |_| {},
                "malformed",
                0,
            )
            .await;
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
        async fn a_held_agent_open_over_the_stream_limit_is_not_answered() {
            held_row(
                crate::SSH_AGENT_ALPN,
                |_| agent_open(),
                |rig| {
                    let full = Arc::new(AgentPeerSlots::new(0));
                    rig.core.agent_slots.insert(rig.ids[1], full);
                },
                "peer_stream_limit",
                0,
            )
            .await;
        }

        /// The four requests a seat's coordinator serves. The set is swapped
        /// without the epoch watch firing, so the loop's own membership check
        /// cannot stand in for the one under test.
        #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
        async fn a_held_coord_request_is_judged_by_the_set_just_installed() {
            let fetch = |rig: &Rig| {
                coord(coord_request::Body::Fetch(FetchRequest {
                    authority_key_sec1: rig.root.root_public_sec1(),
                    installed_epoch: 2,
                }))
            };
            held_row(COORD_ALPN, fetch, |_| {}, "", 0).await;
            let query = |_: &Rig| coord(coord_request::Body::DirQuery(DirectoryQuery {}));
            let listed = |rig: &mut Rig| {
                let state = rig.core.coord.clone().unwrap();
                let entry = NodeAddr {
                    endpoint_id: rig.ids[0].to_vec(),
                    services: vec!["listed".into()],
                    ..Default::default()
                };
                state.directory_publish(rig.ids[0], entry).unwrap();
            };
            held_row(COORD_ALPN, query, listed, "listed", 0).await;
            let publish_entry = |rig: &Rig| {
                coord(coord_request::Body::DirPublish(DirectoryPublish {
                    entry: Some(NodeAddr {
                        endpoint_id: rig.ids[1].to_vec(),
                        ..Default::default()
                    }),
                }))
            };
            held_row(COORD_ALPN, publish_entry, |_| {}, "", 0).await;
            let publish = |_: &Rig| {
                coord(coord_request::Body::Publish(PublishRequest {
                    snapshot: vec![1],
                }))
            };
            held_row(COORD_ALPN, publish, |_| {}, "", 1).await;
        }

        /// A Notify is withheld when the set changes after the loop's own
        /// membership check, while the seat is still opening the stream.
        #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
        async fn a_notify_is_judged_after_its_stream_opens() {
            for next in EVERY {
                let mut rig = Rig::new(COORD_ALPN).await;
                rig.register();
                // One request answered: the loop is past its entry check.
                let query = coord(coord_request::Body::DirQuery(DirectoryQuery {}));
                rig.ask(&query).await;
                let same = rig.snapshot(3, None);
                assert!(
                    rig.core
                        .try_install(&same, SnapshotSource::File, now_unix())
                        .installed()
                );
                until("the Notify's stream is being opened", || {
                    rig.conn.opening.load(SeqCst) == 1
                })
                .await;

                rig.hold_install(4, next).publish();
                rig.conn.may_open.add_permits(1);

                let io = rig.opened.recv().await.unwrap();
                let pushed = PeerStream {
                    io,
                    read: Arc::default(),
                    sent: 0,
                }
                .rest()
                .await;
                if next == Next::SpareDropped {
                    let notify = Notify::decode(&pushed[4..]).unwrap();
                    assert_eq!(notify.epoch, 3, "the control");
                } else {
                    assert_eq!(pushed, b"", "{next:?}: a Notify was sent");
                }
                // A withheld Notify ends nothing: admitted again, the peer is
                // answered on the same connection.
                rig.hold_install(5, Next::SpareDropped).publish();
                assert_ne!(rig.ask(&query).await, b"", "{next:?}: not served again");
                assert!(rig.closes().is_empty(), "{next:?}: closing is the sweep's");
            }
        }

        /// The Pong side. The refused Ping is dropped, its stream stays open,
        /// and once the peer is admitted again its next Ping is answered
        /// there.
        #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
        async fn a_held_ping_gets_no_pong_and_its_stream_is_served_after_a_renewal() {
            for next in EVERY {
                let mut rig = Rig::new(PRESENCE_ALPN).await;
                rig.register();
                let mut pings = rig.open();
                pings.deliver(&encode(Frame::Ping(1))).await;
                assert_eq!(pings.ping_frame().await, Frame::Pong(1));

                let second = encode(Frame::Ping(2));
                pings.deliver(&second[..FRAME_LEN - 1]).await;
                let install = rig.hold_install(3, next);
                pings.deliver(&second[FRAME_LEN - 1..]).await;
                install.publish();

                // The task reads on only once it is done with Ping 2, so that
                // one is judged before the renewal.
                let third = encode(Frame::Ping(3));
                pings.deliver(&third[..FRAME_LEN - 1]).await;
                rig.hold_install(4, Next::SpareDropped).publish();
                pings.deliver(&third[FRAME_LEN - 1..]).await;

                let mut pongs = vec![pings.ping_frame().await];
                if next == Next::SpareDropped {
                    pongs.push(pings.ping_frame().await);
                    assert_eq!(pongs, [Frame::Pong(2), Frame::Pong(3)], "the control");
                } else {
                    assert_eq!(pongs, [Frame::Pong(3)], "{next:?}");
                }
                assert!(rig.closes().is_empty(), "{next:?}: closing is the sweep's");
            }
        }

        /// The Ping side. A refused Ping is not sent and is not counted as
        /// missed, the tick still reports the path, and the next Ping goes out
        /// once the peer is admitted again.
        #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
        async fn a_refused_ping_is_neither_sent_nor_counted_and_the_task_ticks_on() {
            async fn event(events: &mut mpsc::Receiver<Event>) -> &'static str {
                match tokio::time::timeout(PATIENCE, events.recv())
                    .await
                    .expect("the pinger ticks")
                    .expect("the pinger lives")
                {
                    Event::PathReportTick { .. } => "tick",
                    Event::MissedPing { .. } => "missed",
                    Event::Pong { .. } => "pong",
                    _ => "another",
                }
            }
            for next in EVERY {
                let mut rig = Rig::new(PRESENCE_ALPN).await;
                rig.core.keepalive.interval = Duration::from_millis(1);
                rig.conn.may_open.add_permits(1);
                let mut events = rig.events.take().unwrap();
                rig.register();
                let mut pings = PeerStream {
                    io: rig.opened.recv().await.unwrap(),
                    read: Arc::default(),
                    sent: 0,
                };
                assert_eq!(pings.ping_frame().await, Frame::Ping(1));

                // The channel holds one event and tick 1's report is in it, so
                // the second tick waits there with its Ping still to judge.
                rig.hold_install(3, next).publish();
                for expected in ["tick", "tick", "missed", "tick"] {
                    assert_eq!(event(&mut events).await, expected, "{next:?}");
                }
                // The third tick's report is out: the second Ping is settled.
                let sent =
                    tokio::time::timeout(Duration::from_millis(20), pings.ping_frame()).await;
                if next == Next::SpareDropped {
                    assert_eq!(sent.expect("the control"), Frame::Ping(2));
                    continue;
                }
                assert!(sent.is_err(), "{next:?}: sent {sent:?}");

                // Answer the one Ping that did go out. Nothing is owed after
                // that, so no tick may report a miss.
                pings.io.write_all(&encode(Frame::Pong(1))).await.unwrap();
                tokio::time::timeout(PATIENCE, async {
                    while event(&mut events).await != "pong" {}
                })
                .await
                .expect("the pong is reported");
                for _ in 0..3 {
                    assert_eq!(event(&mut events).await, "tick", "{next:?}");
                }

                rig.hold_install(4, Next::SpareDropped).publish();
                tokio::spawn(async move { while events.recv().await.is_some() {} });
                assert_eq!(pings.ping_frame().await, Frame::Ping(2), "{next:?}");
                assert!(rig.closes().is_empty(), "{next:?}: closing is the sweep's");
            }
        }

        /// An accepted agent stream outlives the set it opened under, so each
        /// later message is judged again, after it has waited its turn. The
        /// request already running finishes: that is the admission made
        /// before.
        #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
        async fn an_agent_message_waiting_its_turn_is_judged_by_the_set_just_installed() {
            for next in EVERY {
                let mut rig = Rig::new(crate::SSH_AGENT_ALPN).await;
                rig.handlers.hold = Arc::new(tokio::sync::Semaphore::new(0));
                rig.core.ssh_agent_handler = serve(Arc::new(AcceptingAgent(rig.handlers.clone())));
                rig.register();
                let slots = rig.core.agent_slots[&rig.ids[1]].clone();
                let seen = rig.handlers.seen.clone();
                let (mut first, mut second) = (rig.open(), rig.open());
                for stream in [&mut first, &mut second] {
                    stream.deliver(&agent_open()).await;
                    let _: crate::ssh_agent::AgentDecision = stream.next().await;
                }
                first.deliver(&agent_request(b"first")).await;
                until("the first request runs", || {
                    seen.lock().unwrap().requests.len() == 1
                })
                .await;
                second.deliver(&agent_request(b"second")).await;

                rig.hold_install(3, next).publish();
                rig.handlers.hold.add_permits(1000);

                let reply: AgentFrame = first.next().await;
                assert!(says(&frame(&reply), COUNTED), "{next:?}: admitted before");
                if next == Next::SpareDropped {
                    let reply: AgentFrame = second.next().await;
                    assert!(says(&frame(&reply), COUNTED), "the control");
                    assert_eq!(seen.lock().unwrap().epochs, [2, 3], "the control");
                    continue;
                }
                assert_eq!(second.rest().await, b"", "{next:?}: answered");
                until("the refused stream's close row", || {
                    !seen.lock().unwrap().ended.is_empty()
                })
                .await;
                // The stream that was served is judged again at its next
                // message.
                first.deliver(&agent_request(b"third")).await;
                assert_eq!(first.rest().await, b"", "{next:?}: answered");
                until("both streams release their slots", || slots.held() == 0).await;
                let seen = seen.lock().unwrap();
                assert_eq!(seen.requests, [b"first".to_vec()], "{next:?}");
                assert_eq!(
                    seen.ended,
                    [
                        (AgentStreamEnd::MeshClosed, 1),
                        (AgentStreamEnd::MeshClosed, 2)
                    ],
                    "{next:?}"
                );
                assert!(rig.closes().is_empty(), "{next:?}: closing is the sweep's");
            }
        }

        /// A refusal ends that request and not the loop: a certificate that
        /// lapses and is renewed before the next sweep keeps its connection,
        /// and the connection is still served.
        #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
        async fn a_lapse_and_a_renewal_leave_the_connection_served() {
            type Ask = fn(&Rig) -> Vec<u8>;
            let query: Ask = |_| coord(coord_request::Body::DirQuery(DirectoryQuery {}));
            let rows: [(&[u8], Ask); 5] = [
                (STOA_ALPN, Rig::stoa_request),
                (INFERENCE_ALPN, Rig::inference_request),
                (COORD_ALPN, query),
                (SSH_ALPN, |_| ssh_open()),
                (crate::SSH_AGENT_ALPN, |_| agent_open()),
            ];
            let mut got = vec![];
            for (alpn, ask) in rows {
                let mut rig = Rig::new(alpn).await;
                rig.register();
                let mut answered = vec![];
                for (epoch, next) in [(3, Next::SpareDropped), (4, Next::Lapsed)] {
                    rig.hold_install(epoch, next).publish();
                    answered.push(!rig.ask(&ask(&rig)).await.is_empty());
                }
                rig.hold_install(5, Next::SpareDropped).publish();
                // A loop that has ended never reads the request.
                let mut stream = rig.open();
                let _ = stream.io.write_all(&ask(&rig)).await;
                let renewed = tokio::time::timeout(Duration::from_secs(2), async {
                    let mut bytes = vec![];
                    let _ = stream.io.read_to_end(&mut bytes).await;
                    !bytes.is_empty()
                })
                .await;
                answered.push(renewed.unwrap_or(false));
                got.push((String::from_utf8_lossy(alpn).into_owned(), answered));
                assert!(rig.closes().is_empty(), "closing is the sweep's");
            }
            let expected = rows.map(|(alpn, _)| {
                let alpn = String::from_utf8_lossy(alpn).into_owned();
                (alpn, vec![true, false, true])
            });
            assert_eq!(got, expected, "(current, lapsed, renewed)");
        }

        /// The peer chooses how many requests it sends, so it must not choose
        /// how many lines the log gets: one for a run of refusals on its
        /// connection, and one more after it has been admitted again. Every
        /// WARN counts here, whoever writes it. On one thread, so the
        /// subscriber sees the serving task's events.
        #[tokio::test]
        async fn a_refused_peer_drives_one_warn_per_run_on_each_protocol() {
            type Ask = fn(&Rig) -> Vec<u8>;
            let query: Ask = |_| coord(coord_request::Body::DirQuery(DirectoryQuery {}));
            // The lines a member's one request leaves between the two runs:
            // only an agent stream over the limit has one, its typed refusal's.
            let rows: [(&str, &[u8], Ask, usize); 6] = [
                ("stoa", STOA_ALPN, Rig::stoa_request, 0),
                ("inference", INFERENCE_ALPN, Rig::inference_request, 0),
                ("coord", COORD_ALPN, query, 0),
                ("ssh", SSH_ALPN, |_| ssh_open(), 0),
                ("agent", crate::SSH_AGENT_ALPN, |_| agent_open(), 0),
                (
                    "agent over the limit",
                    crate::SSH_AGENT_ALPN,
                    |_| agent_open(),
                    1,
                ),
            ];
            for (at, alpn, ask, admitted) in rows {
                let mut rig = Rig::new(alpn).await;
                if at == "agent over the limit" {
                    let full = Arc::new(AgentPeerSlots::new(0));
                    rig.core.agent_slots.insert(rig.ids[1], full);
                }
                rig.register();
                // One request answered: the loop is past its entry check.
                rig.ask(&ask(&rig)).await;
                let logged = crate::carrier::testing::Warns::default();
                let _guard = tracing::subscriber::set_default(logged.clone());
                let mut lines = vec![];
                for (epoch, next, asks) in [
                    (3, Next::Lapsed, 3),
                    (4, Next::SpareDropped, 1),
                    (5, Next::KeyDropped, 2),
                ] {
                    rig.hold_install(epoch, next).publish();
                    for _ in 0..asks {
                        let answered = !rig.ask(&ask(&rig)).await.is_empty();
                        assert_eq!(answered, next == Next::SpareDropped, "{at}: {next:?}");
                    }
                    lines.push(logged.logged().len());
                }
                assert_eq!(
                    lines,
                    [1, 1 + admitted, 2 + admitted],
                    "{at}: {:?}",
                    logged.logged()
                );
            }
        }

        /// Presence has two tasks that ask, the pinger and the attendant, and
        /// they share one memory: a run that refuses both leaves one line. On
        /// one thread, where a Ping is judged in the poll that reads its last
        /// byte, so once it is read it has been judged.
        #[tokio::test]
        async fn a_refused_run_on_presence_leaves_one_warn_for_both_tasks() {
            let mut rig = Rig::new(PRESENCE_ALPN).await;
            rig.core.keepalive.interval = Duration::from_millis(1);
            rig.conn.may_open.add_permits(1);
            let ticks = Arc::new(AtomicUsize::new(0));
            let mut events = rig.events.take().unwrap();
            let counted = ticks.clone();
            tokio::spawn(async move {
                while let Some(event) = events.recv().await {
                    if let Event::PathReportTick { .. } = event {
                        counted.fetch_add(1, SeqCst);
                    }
                }
            });
            rig.register();
            let mut pings = rig.open();
            let logged = crate::carrier::testing::Warns::default();
            let _guard = tracing::subscriber::set_default(logged.clone());
            let mut lines = vec![];
            for (seq, epoch, next) in [
                (1, 3, Next::Lapsed),
                (2, 4, Next::SpareDropped),
                (3, 5, Next::KeyDropped),
            ] {
                rig.hold_install(epoch, next).publish();
                // A tick reports and then asks, so the third report after the
                // install has two whole asks behind it.
                let from = ticks.load(SeqCst);
                until("the pinger asks", || ticks.load(SeqCst) >= from + 3).await;
                pings.deliver(&encode(Frame::Ping(seq))).await;
                lines.push(logged.logged().len());
            }
            assert_eq!(lines, [1, 1, 2], "{:?}", logged.logged());
            assert_eq!(pings.ping_frame().await, Frame::Pong(2), "the control");
        }

        /// What an earlier admission may still do: the request already running
        /// when a real install drops its carrier's key finishes and answers.
        /// The next one does not start, and the sweep closes the connection.
        #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
        async fn work_admitted_before_the_install_may_finish() {
            let mut rig = Rig::new(STOA_ALPN).await;
            rig.handlers.hold = Arc::new(tokio::sync::Semaphore::new(0));
            rig.core.stoa_handler = serve(Arc::new(rig.handlers.clone()));
            rig.register();
            let seen = rig.handlers.seen.clone();
            let mut running = rig.open();
            running.deliver(&rig.stoa_request()).await;
            until("the request runs", || {
                seen.lock().unwrap().epochs.len() == 1
            })
            .await;

            let dropped = rig.snapshot(3, Some(Next::KeyDropped));
            assert!(
                rig.core
                    .try_install(&dropped, SnapshotSource::File, now_unix())
                    .installed()
            );
            rig.handlers.hold.add_permits(1000);

            assert!(says(&running.rest().await, COUNTED), "the earlier request");
            assert_eq!(rig.ask(&rig.stoa_request()).await, b"", "the next one");
            assert_eq!(seen.lock().unwrap().epochs, [2]);
            assert!(rig.closes().is_empty(), "closing is the sweep's");
            rig.core.sweep(now_unix());
            assert_eq!(rig.closes(), [(CLOSE_REVOKED, b"revoked".to_vec())]);
        }
    }
}
