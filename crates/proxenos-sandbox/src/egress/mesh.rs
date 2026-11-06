// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The egress proxy's `.mesh` branch: the dial seam (gortyn/5.3 P5-2c).
//!
//! A CONNECT to a declared fleet seat (`<uuid>.mesh:22`) never reaches the
//! resolver. After the proxy's own rungs (row 5's whole-request check, the
//! `NetworkPolicy` re-check, the `SshDial` re-check) it hands the seat to
//! this seam: a LOCAL pre-check that makes no mesh contact (rows 6c and 6d),
//! then — after the per-sandbox stream cap (6e) and the `allowed` row — the
//! dial itself, over the same dialer and pin store the host's tag-102 door
//! uses (step 8).
//!
//! A one-implementer trait, forced by the dependency direction: the kernel
//! depends on this crate, never the reverse, so the dialer and the pin store
//! cannot be named here. The kernel implements it; the daemon installs that
//! implementation into the late-bound [`MeshDialSlot`] once the mesh dialer
//! exists. An empty slot is row 6b, "seam unset": mesh is off on this seat.

use std::sync::{Arc, OnceLock};

use proxenos_types::{SandboxId, SessionId, UserId};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::OwnedSemaphorePermit;

/// Concurrent `.mesh` streams one sandbox may hold (gortyn/phase-5 decision
/// 5): 4× the measured `remote-gate` peak of 1 — room for the gate, a shell,
/// a git operation and a spare — and at most 40% of the target sshd's stock
/// `MaxStartups` threshold of 10, so no one sandbox can trip it alone. A
/// hypothesis until gortyn/5.4 measures the peak live.
pub const MESH_STREAM_LIMIT: usize = 4;

/// Why the seam's LOCAL pre-check refused — each decidable from this seat's
/// own state, with no mesh contact, so the proxy refuses it BEFORE step 7
/// (the 2026-09-27 design review's F3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeshPrecheckRefusal {
    /// Row 6c: the target is this seat's own device.
    SelfTarget,
    /// Row 6d: the host's pin store holds no key for the seat. The branch
    /// never pins (PRD decision 4): the operator dials the seat once from
    /// the host, then relaunches.
    Unpinned,
    /// Row 6d: the pin store could not be read or parsed. A fault, never an
    /// absent pin (the Codex review's F3). The text is for the proxy's log.
    PinStoreFault(String),
}

impl MeshPrecheckRefusal {
    /// The appended `network.connection_denied` reason for this refusal.
    pub fn denial_reason(&self) -> &'static str {
        match self {
            Self::SelfTarget => "mesh_self_target",
            Self::Unpinned => "mesh_seat_unpinned",
            Self::PinStoreFault(_) => "internal",
        }
    }
}

/// Why step 8 failed, after the `allowed` row: each answers an unclean,
/// zero-byte `network.connection_closed`, none writes a pin, and none is a
/// retroactive `denied` row. The CLASS — never the message, which may name
/// the seat, the dialer's own text or the host's pin-store path — picks the
/// sandbox-visible status line ([`Self::phrase_token`]; `future/0214`, the
/// operator's Q3 ruling, 2026-11-04). The message is the proxy's WARN line.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MeshDialFailure {
    /// The dial itself failed: an unknown peer, an unreachable seat, a
    /// protocol fault, or the mesh dialer gone. May pass: `502`.
    #[error("mesh dial failed: {0}")]
    Dial(String),
    /// The target seat refused the dial (its admission verdict). Final: `403`.
    /// The target's reason stays in the WARN line, never the status line.
    #[error("mesh dial failed: {0}")]
    Refused(String),
    /// The admitted stream's served host keys did not verify against the pins
    /// — a mismatch, or a pin removed since the pre-check — so the stream was
    /// dropped before the splice. Final until the operator re-pins from the
    /// host: `403`.
    #[error("seat host key not verified: {0}")]
    HostKey(String),
    /// The verify could not run: the host's pin store could not be read, or
    /// the served key material does not parse. May pass: `502`, as every
    /// step-8 failure but the two final classes. (The same store fault at
    /// row 6d, before `allowed`, is a denied row: `403` with the registered
    /// reason `internal`, like every pre-`allowed` refusal but
    /// `dns_resolution_failed` — so one fault answers differently before and
    /// after `allowed`, by the shapes the operator ruled for each.)
    #[error("seat host key not verified: {0}")]
    HostKeyFault(String),
}

/// The closed vocabulary a `.mesh` dial failure names in its status line
/// (`future/0214`): append-only, one token per [`MeshDialFailure`] class
/// family, never a peer- or sandbox-chosen byte.
pub const MESH_DIAL_PHRASE_TOKENS: &[&str] = &[
    "mesh_target_refused",
    "mesh_host_key_unverified",
    "mesh_dial_failed",
];

impl MeshDialFailure {
    /// The token this failure's status line carries.
    pub fn phrase_token(&self) -> &'static str {
        match self {
            Self::Refused(_) => MESH_DIAL_PHRASE_TOKENS[0],
            Self::HostKey(_) => MESH_DIAL_PHRASE_TOKENS[1],
            Self::Dial(_) | Self::HostKeyFault(_) => MESH_DIAL_PHRASE_TOKENS[2],
        }
    }

    /// Whether the failure is final for this dial (`403`) rather than one a
    /// later attempt may pass (`502`).
    pub fn is_final(&self) -> bool {
        matches!(self, Self::Refused(_) | Self::HostKey(_))
    }
}

/// The principal a branch dial acts for — the dialer's flow row
/// (gortyn/5.3 P5-4): the sandbox's owner, its registered session, and the
/// sandbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeshDialActor {
    /// The sandbox's owner.
    pub user: UserId,
    /// The session its capabilities are bound to.
    pub session: SessionId,
    /// The sandbox the dial is for.
    pub sandbox: SandboxId,
}

/// The admitted stream a branch dial returns, raw both ways from byte 0.
pub trait MeshTunnel: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> MeshTunnel for T {}

/// The dial seam. See the module docs.
#[async_trait::async_trait]
pub trait MeshDialSeam: Send + Sync {
    /// Rows 6c and 6d, in that order: the seat is not this seat's own
    /// device, and the host's pin store holds a key for it. Reads local
    /// state only — never the mesh.
    fn precheck(&self, seat: &str) -> Result<(), MeshPrecheckRefusal>;

    /// Step 8: dial `seat`'s sshd and verify its served host keys against
    /// the pins, never writing one.
    ///
    /// `slot` is this sandbox's stream-cap permit (row 6e). It belongs to the
    /// dial's WORK (the Codex review's Q1): released at once if this call is
    /// cancelled before the dial is enqueued, otherwise only when the dial
    /// fails or the returned stream — even one a cancelled caller orphaned —
    /// drops.
    async fn dial(
        &self,
        seat: &str,
        actor: MeshDialActor,
        slot: OwnedSemaphorePermit,
    ) -> Result<Box<dyn MeshTunnel>, MeshDialFailure>;
}

/// Where the seam lands once the mesh dialer exists. The proxies are built
/// before the mesh supervisor starts, so the daemon hands every proxy one
/// clone of this and sets it after (the `ForwarderSlot` precedent). It stays
/// empty on a seat whose mesh never comes up: row 6b.
pub type MeshDialSlot = Arc<OnceLock<Arc<dyn MeshDialSeam>>>;
