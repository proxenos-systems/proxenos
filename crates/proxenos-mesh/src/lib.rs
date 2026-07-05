// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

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
//! Scoped hard: M1.3 mesh connections carry the presence protocol and NOTHING
//! else — no IPC dispatch, no session mint, no attribution over the mesh
//! (`future/0022`); unexpected streams on the presence ALPN are closed unread.
//!
//! # ALPN registry (append-only — ALPN strings are wire-visible forever)
//!
//! Production ALPNs are namespaced `proxenos/<service>/<version>`:
//!
//! | ALPN | status |
//! |---|---|
//! | `proxenos/presence/1` | **bound** (byzantion/1.3, `PRESENCE_ALPN`) |
//! | `proxenos/coord/1` | **bound** (byzantion/2.1, `COORD_ALPN` — agora's coordination service: membership fetch/publish/notify + the advisory directory; served by `proxenos-agora`, spoken client-side by the daemon) |
//! | `proxenos/a2a/1` | RESERVED name — no implementation (the A2A tunneling semantics stay a two-way door) |
//! | `proxenos/inference/1` | RESERVED name — no implementation (byzantion/phase-4) |
//!
//! # Close-code table (documented consts; informational, never trust-bearing)
//!
//! | code | meaning |
//! |---|---|
//! | 0 | `CLOSE_SHUTDOWN` — daemon shutdown |
//! | 1 | `CLOSE_ADMISSION_REJECT` — the admission hook's reject (emitted in proxenos-ipc) |
//! | 2 | `CLOSE_REVOKED` — epoch sweep teardown |
//! | 3 | `CLOSE_KEEPALIVE_TIMEOUT` — presence verdict |
//! | 4 | `CLOSE_PROTOCOL_ERROR` — keepalive protocol violation (a recorded M1.3 addition: the spec's table assigned no code for it) |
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
//! `coordinator_disconnected{coordinator}` (byzantion/2.1 — the `source`
//! field on the three snapshot events is byzantion/2.1's appended field,
//! `source ∈ {file, coordinator}` append-only; field growth is additive,
//! never a rename).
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
pub mod coord;
#[cfg(feature = "mesh")]
mod coordinator;
#[cfg(feature = "mesh")]
pub mod endpoint;
#[cfg(feature = "mesh")]
mod keepalive;
#[cfg(feature = "mesh")]
mod keyfile;
#[cfg(feature = "mesh")]
pub mod presence;
#[cfg(feature = "mesh")]
mod supervisor;

#[cfg(feature = "mesh")]
pub use keyfile::{KeyfileError, TransportKey, load_or_create_transport_key, load_transport_key};
/// Re-exported for the daemon wiring (the policy is part of [`MeshConfig`]'s
/// surface; consumers should not need a direct proxenos-mesh-cert edge).
#[cfg(feature = "mesh")]
pub use proxenos_mesh_cert::VerifierPolicy;
#[cfg(feature = "mesh")]
pub use supervisor::{
    CoordinatorPeer, KeepaliveConfig, MeshConfig, MeshEvent, MeshStartError, MeshSupervisor,
    StaticPeer,
};

/// The ONE ALPN this supervisor binds (see the crate-level registry table).
#[cfg(feature = "mesh")]
pub const PRESENCE_ALPN: &[u8] = b"proxenos/presence/1";

/// The coordination-service ALPN (byzantion/2.1; see the crate-level registry
/// table). BOUND by `proxenos-agora`'s coordinator half; the daemon speaks it
/// CLIENT-side only (dialed connections to configured coordinators — never
/// bound on the daemon's own endpoint).
#[cfg(feature = "mesh")]
pub const COORD_ALPN: &[u8] = b"proxenos/coord/1";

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
///
/// `inference` / `a2a` slots exist implicitly (the ALPN reservations) and
/// stay UNPUBLISHED until their ALPNs bind (byzantion/phase-4; NO model IDs
/// or namespace strings enter the directory before the phase-4 ADR).
#[cfg(feature = "mesh")]
pub const PRESENCE_SERVICE: &str = "presence";

/// Application close code: daemon shutdown.
#[cfg(feature = "mesh")]
pub const CLOSE_SHUTDOWN: u32 = 0;
/// Application close code: admission reject. Emitted by proxenos-ipc's
/// `AdmissionHook` at `after_handshake` — documented here so the table is in
/// one place; this crate never sends it.
#[cfg(feature = "mesh")]
pub const CLOSE_ADMISSION_REJECT: u32 = 1;
/// Application close code: the peer left the `AuthorizedSet` (epoch sweep).
#[cfg(feature = "mesh")]
pub const CLOSE_REVOKED: u32 = 2;
/// Application close code: the keepalive presence verdict.
#[cfg(feature = "mesh")]
pub const CLOSE_KEEPALIVE_TIMEOUT: u32 = 3;
/// Application close code: keepalive protocol violation (unknown frame kind,
/// or frames on the wrong stream). A recorded M1.3 addition to the spec's
/// 0–3 table, which assigned no code for the violation close it requires.
#[cfg(feature = "mesh")]
pub const CLOSE_PROTOCOL_ERROR: u32 = 4;
