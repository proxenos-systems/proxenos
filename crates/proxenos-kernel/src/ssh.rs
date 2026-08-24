// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The kernel's outbound ssh seam (gortyn/2.1 P2-2): the [`SshDialer`]
//! trait the daemon implements over its mesh supervisor's `SshClient` and
//! installs into [`crate::Kernel::ssh_dialer`] after mesh startup — the
//! `peer_audit` idiom, in its own per-plane module (the 2.2 IPC door grows
//! `dispatch/ssh.rs` beside it).
//!
//! The kernel side stays mesh-free: no iroh, no ALPN — and unlike the a2a
//! seam there is no capability key ANYWHERE in an ssh dial (admission
//! authority lives on the target, whose plane judges the dialer's device
//! uuid at admission; the wire carries no envelope). Hence no
//! `outbound_ready` and no mint-shaped error variants.

use async_trait::async_trait;
use proxenos_types::{SessionId, UserId};

/// The dial's stream bound — the kernel's OWN trait, not the transport
/// crate's `MeshStream`, because that seam is `mesh`-feature-gated and this
/// module compiles in the no-mesh build too (the opt-out lane; the seam is
/// simply never SET there). The bound is identical, so any transport stream
/// — and the daemon's counting guard around one — boxes into it via the
/// blanket impl.
pub trait SshStream: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send {}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send> SshStream for T {}

/// Why an outbound ssh dial failed — [`crate::a2a::PeerAuditError`]'s shape
/// minus the mint variants (see the module docs). The 2.2 dispatch arm maps
/// these onto the eight wire error codes (no new codes, the standing rule):
/// `UnknownPeer` → `not_found`, `Unavailable` → `unavailable`, `Refused` →
/// `permission_denied`, `Protocol` → `internal`.
#[derive(Debug)]
pub enum SshDialError {
    /// The named peer device is not in this seat's installed authorized set.
    UnknownPeer(String),
    /// The mesh/peer is unreachable (dial failure, timeout, supervisor
    /// stopped, or mesh off on this seat).
    Unavailable(String),
    /// The target refused admission; carries the append-only denial reason
    /// VERBATIM (future/0096 — the door relays it unedited).
    Refused(String),
    /// A structural fault — a protocol violation, including the
    /// empty-host_keys version-skew refusal (the P2-4 dialer half).
    Protocol(String),
}

/// What a successful dial returns: the RAW admitted stream — already
/// wrapped in the daemon's flow-audit close guard, so dropping it lands the
/// `ssh.stream_closed` row — and the target's pin material (non-empty by
/// construction: an empty set refused pre-splice inside the mesh leg).
pub struct SshDialed {
    /// The admitted stream, raw both ways from byte 0. The caller pumps —
    /// proxd never terminates SSH.
    pub stream: Box<dyn SshStream>,
    /// The target's sshd host public keys, one `"<type> <base64>"` line per
    /// key — the 2.2 pin store's input.
    pub host_keys: Vec<String>,
}

/// The outbound ssh seam: implemented by the daemon over the mesh
/// supervisor's `SshClient` and installed into
/// [`crate::Kernel::ssh_dialer`] after mesh startup. Never set when mesh is
/// off; the 2.2 dispatch arm answers `unavailable` then.
#[async_trait]
pub trait SshDialer: Send + Sync {
    /// Open one admitted ssh stream to `target_service` on
    /// `peer_device_uuid` (a live outbound connection is reused when the
    /// supervisor's registry holds one).
    ///
    /// The actor tuple is the LOCAL session driving the dial (the 2.2 door
    /// supplies the real caller; tests synthesize one) — it lands in the
    /// dialed-side `ssh.stream_closed` actor columns, never on the wire:
    /// the target attributes the dialer by its device uuid from its own
    /// admission snapshot, not by anything the dialer asserts.
    async fn open_ssh(
        &self,
        peer_device_uuid: String,
        target_service: String,
        actor_user: Option<UserId>,
        actor_session: Option<SessionId>,
    ) -> Result<SshDialed, SshDialError>;
}
