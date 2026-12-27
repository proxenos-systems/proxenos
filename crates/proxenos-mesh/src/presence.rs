// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The pure presence state machine — per-connection Up|Degraded|Gone with
//! observation-based reasons (the `TerminationReason` idiom: a reason states
//! what was OBSERVED, never what is inferred), plus the peer-level fold over a
//! peer's live connections.
//!
//! Deliberately IO-free (no tokio, no iroh, no clocks): the caller translates
//! time and bytes into [`Input`]s and executes each returned [`Step`], so the
//! full transition matrix is table-testable and the two crate invariants
//! (Gone is absorbing; miss counters are monotone between pongs) are
//! proptestable. `PathMetrics` are deliberately NOT an input — path changes
//! are advisory only, never a state input.

use crate::{CLOSE_KEEPALIVE_TIMEOUT, CLOSE_RELAY_DEAUTHORIZED, CLOSE_REVOKED, CLOSE_SHUTDOWN};

/// Which end of a connection has no capability key (coordinator-roles part 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeylessEnd {
    /// The remote endpoint is a keyless member.
    Peer,
    /// This seat is itself a keyless member.
    Local {
        /// Whether this seat dialed the connection. It decides what the peer
        /// reads, and is not in the rendered reason: our log names the end.
        dialed: bool,
    },
}

impl std::fmt::Display for KeylessEnd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Peer => write!(f, "peer"),
            Self::Local { .. } => write!(f, "local"),
        }
    }
}

/// Why a connection reached [`ConnHealth::Gone`]. Gone is terminal PER
/// CONNECTION — presence recovers via a redial creating a NEW supervised
/// connection, never by resurrecting this one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoneReason {
    /// A membership ended on this connection: the epoch sweep found the peer
    /// outside the `AuthorizedSet`, or this seat is itself no longer a member
    /// and closed what it could no longer cover (`future/0120`).
    Revoked,
    /// One end is a member with no capability key, which may only coordinate
    /// (coordinator-roles part 1). Distinct from [`Self::Revoked`], which is
    /// false of it: the membership stands, and the key's removal was signed.
    /// Three closes carry it: a keyless peer's connections; what this seat
    /// dialed, once it has no key itself; and then also what it serves under a
    /// grant, since no grant covers anything on a seat with no key (ssh: not at
    /// posture `audit`, where the handler retains every stream).
    Keyless {
        /// The end that has no key.
        end: KeylessEnd,
    },
    /// The ceiling sweep found the connection's selected path transiting a
    /// relay outside the effective relay set (byzantion/5.3).
    RelayDeauthorized,
    /// The grant sweep found an admitted ssh stream no longer covered by any
    /// installed grant (gortyn/1.1). Distinct from [`Self::Revoked`] because
    /// the operator actions differ: "a membership ended" and "this peer's ssh
    /// grant went away" are answered on different screens.
    GrantRevoked,
    /// The keepalive miss counter crossed the gone threshold.
    KeepaliveTimeout,
    /// The peer closed gracefully, carrying its application code + reason
    /// (H8's fast, informative path).
    PeerClosed {
        /// The peer's application close code.
        code: u64,
        /// The peer's close reason (lossily decoded for display).
        reason: String,
    },
    /// This daemon is shutting down.
    LocalShutdown,
    /// Transport-level loss (QUIC idle timeout, reset, protocol violation) —
    /// the connection died without the peer expressing an application close.
    TransportError(String),
}

impl std::fmt::Display for GoneReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Revoked => write!(f, "revoked"),
            Self::Keyless { end } => write!(f, "keyless({end})"),
            Self::RelayDeauthorized => write!(f, "relay_deauthorized"),
            Self::GrantRevoked => write!(f, "grant_revoked"),
            Self::KeepaliveTimeout => write!(f, "keepalive_timeout"),
            Self::PeerClosed { code, reason } => {
                write!(f, "peer_closed(code={code}, reason={reason:?})")
            }
            Self::LocalShutdown => write!(f, "local_shutdown"),
            Self::TransportError(e) => write!(f, "transport_error({e:?})"),
        }
    }
}

/// A single supervised connection's health.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnHealth {
    /// Keepalive flowing (or not yet due).
    Up,
    /// Misses crossed the degraded threshold; a pong recovers to Up.
    Degraded,
    /// Terminal (absorbing): no input transitions out of Gone.
    Gone(GoneReason),
}

impl std::fmt::Display for ConnHealth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Up => write!(f, "up"),
            Self::Degraded => write!(f, "degraded"),
            Self::Gone(_) => write!(f, "gone"),
        }
    }
}

/// An observation fed to the machine. Each corresponds to something a
/// supervisor task actually SAW — never an inference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// A pong matched an outstanding ping (resets the miss counter).
    Pong,
    /// A keepalive interval elapsed with the previous ping unanswered.
    MissedPing,
    /// The peer closed the connection with an application code + reason.
    PeerClosed {
        /// The peer's application close code.
        code: u64,
        /// The peer's close reason (lossily decoded).
        reason: String,
    },
    /// A membership ended on this connection: the epoch sweep found the peer
    /// outside the `AuthorizedSet`, or this seat is itself no longer a member
    /// and closed what it could no longer cover (`future/0120`).
    Revoked,
    /// The installed set holds one end as a member with no capability key
    /// (coordinator-roles part 1).
    Keyless {
        /// The end that has no key.
        end: KeylessEnd,
    },
    /// The ceiling sweep found the connection's selected path transiting a
    /// relay outside the effective relay set (byzantion/5.3).
    RelayDeauthorized,
    /// The grant sweep found an admitted ssh stream no longer covered by any
    /// installed grant (gortyn/1.1).
    GrantRevoked,
    /// This daemon is shutting down.
    LocalShutdown,
    /// The connection died at the transport level (or violated the keepalive
    /// protocol — the caller closes with its own code in that case).
    TransportError(String),
}

/// Miss thresholds (counts of consecutive unanswered keepalive intervals).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thresholds {
    /// Misses at which Up degrades.
    pub degraded_misses: u32,
    /// Misses at which Degraded goes Gone (keepalive timeout).
    pub gone_misses: u32,
}

/// What the caller must DO after feeding an [`Input`] — the machine itself
/// never performs IO.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Step {
    /// `(from, to)` when the health changed; `None` for a no-op input.
    pub transition: Option<(ConnHealth, ConnHealth)>,
    /// A close the caller must issue on the connection (code, reason bytes).
    pub close: Option<(u32, &'static [u8])>,
}

/// One connection's presence machine.
#[derive(Debug, Clone)]
pub struct ConnMachine {
    health: ConnHealth,
    misses: u32,
    thresholds: Thresholds,
}

impl ConnMachine {
    /// A freshly-registered connection starts Up: registration implies the
    /// admission gate already passed and the transport handshake completed.
    pub fn new(thresholds: Thresholds) -> Self {
        Self {
            health: ConnHealth::Up,
            misses: 0,
            thresholds,
        }
    }

    /// Current health.
    pub fn health(&self) -> &ConnHealth {
        &self.health
    }

    /// Current consecutive-miss count (monotone between [`Input::Pong`]s —
    /// the proptest hook).
    pub fn misses(&self) -> u32 {
        self.misses
    }

    /// Feed one observation; returns what the caller must do. Gone is
    /// absorbing: every input in Gone yields a no-op [`Step`].
    pub fn on_input(&mut self, input: Input) -> Step {
        if matches!(self.health, ConnHealth::Gone(_)) {
            return Step::default();
        }
        let from = self.health.clone();
        let mut close = None;
        match input {
            Input::Pong => {
                self.misses = 0;
                self.health = ConnHealth::Up;
            }
            Input::MissedPing => {
                self.misses = self.misses.saturating_add(1);
                if self.misses >= self.thresholds.gone_misses {
                    self.health = ConnHealth::Gone(GoneReason::KeepaliveTimeout);
                    close = Some((CLOSE_KEEPALIVE_TIMEOUT, b"keepalive-timeout" as &[u8]));
                } else if self.misses >= self.thresholds.degraded_misses {
                    self.health = ConnHealth::Degraded;
                }
            }
            Input::PeerClosed { code, reason } => {
                self.health = ConnHealth::Gone(GoneReason::PeerClosed { code, reason });
            }
            Input::Revoked => {
                self.health = ConnHealth::Gone(GoneReason::Revoked);
                close = Some((CLOSE_REVOKED, b"revoked" as &[u8]));
            }
            // CLOSE_REVOKED again. A keyless peer reads `revoked`: it is told
            // that it is out, not why. So does a keyed peer whose own dial this
            // seat served before it lost its key. A peer this seat dialed is
            // told which end has no key: those bytes name the dialer, so no
            // other close may send them.
            Input::Keyless { end } => {
                self.health = ConnHealth::Gone(GoneReason::Keyless { end });
                let reason: &[u8] = match end {
                    KeylessEnd::Peer | KeylessEnd::Local { dialed: false } => b"revoked",
                    KeylessEnd::Local { dialed: true } => b"dialer-has-no-capability-key",
                };
                close = Some((CLOSE_REVOKED, reason));
            }
            Input::RelayDeauthorized => {
                self.health = ConnHealth::Gone(GoneReason::RelayDeauthorized);
                close = Some((CLOSE_RELAY_DEAUTHORIZED, b"relay-deauthorized" as &[u8]));
            }
            // Shares CLOSE_REVOKED with membership revocation; the reason bytes
            // stay distinguishable, so a peer reading its close reason can tell
            // a membership loss (`revoked`: its own, or the closing seat's)
            // from a grant omission (`grant-revoked`). A lost capability key,
            // its own or the closing seat's, reads `revoked` too. Whose cert
            // lapsed is in each side's lapse report, not in the reason; a
            // removal is in no lapse report.
            Input::GrantRevoked => {
                self.health = ConnHealth::Gone(GoneReason::GrantRevoked);
                close = Some((CLOSE_REVOKED, b"grant-revoked" as &[u8]));
            }
            Input::LocalShutdown => {
                self.health = ConnHealth::Gone(GoneReason::LocalShutdown);
                close = Some((CLOSE_SHUTDOWN, b"shutdown" as &[u8]));
            }
            Input::TransportError(e) => {
                self.health = ConnHealth::Gone(GoneReason::TransportError(e));
            }
        }
        Step {
            transition: (from != self.health).then(|| (from, self.health.clone())),
            close,
        }
    }
}

/// Peer-level presence, derived over a peer's live supervised connections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeerPresence {
    /// At least one connection is Up.
    Up,
    /// No Up connection, at least one Degraded.
    Degraded,
    /// No live connections (Gone connections are removed at teardown, so an
    /// empty set means the peer is gone until a redial registers a new one).
    Gone,
}

impl std::fmt::Display for PeerPresence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Up => write!(f, "up"),
            Self::Degraded => write!(f, "degraded"),
            Self::Gone => write!(f, "gone"),
        }
    }
}

/// The pure fold: any Up → Up; else any Degraded → Degraded; else Gone
/// (an empty iterator folds to Gone — no live connections IS gone).
pub fn derive_peer<'a>(healths: impl Iterator<Item = &'a ConnHealth>) -> PeerPresence {
    let mut presence = PeerPresence::Gone;
    for h in healths {
        match h {
            ConnHealth::Up => return PeerPresence::Up,
            ConnHealth::Degraded => presence = PeerPresence::Degraded,
            ConnHealth::Gone(_) => {}
        }
    }
    presence
}
