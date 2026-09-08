// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! P3-4 — `session-bind@openssh.com` (OpenSSH `PROTOCOL.agent`): the
//! per-connection destination channel, the forwarding taint, and the rule
//! that joins it to the to-be-signed blob at sign time.
//!
//! A client that has just finished key exchange tells the agent where it is:
//! `string hostkey, string session identifier, string signature, bool
//! is_forwarding`, the signature being the server's KEX signature over the
//! session identifier. The bind is a proof only once that signature VERIFIES;
//! an unverified bind is discarded and proves nothing (PRD decision 3's
//! destination note). A bind with `is_forwarding` set is the client
//! announcing a forwarded agent channel — a sandbox re-exporting its brokered
//! socket to a further host — and is refused AND taints the connection: every
//! later request on it answers FAILURE, whatever it is (PRD decision 2's
//! forwarding note). The taint is the control, not the refusal, because
//! OpenSSH's client treats a failed bind as debug-level and forwards anyway.
//!
//! Refusal order, pinned by the table twin: (1) the four-field structural
//! parse — no state change; (2) `is_forwarding != 0`, ANY nonzero byte as
//! OpenSSH reads it — taint, before anything else is looked at, so a
//! forwarding bind with a bad signature or an unsupported host key still
//! taints; (3) the session id's bounds (`AGENT_MAX_SID_LEN`); (4) the host
//! key; (5)–(6) the signature, "cannot check" kept apart from "does not
//! verify"; (7) a bind already recorded on this connection — OpenSSH refuses
//! ANY second bind on an auth-bound socket, identical or not; (8) record. At
//! most one bind is ever recorded, since forwarding binds taint instead. The
//! last attempt's outcome is kept for audit: it is what tells "the client
//! bound", "its bind was refused because X", and "it never bound" apart —
//! the PRD's client-capability field.
//!
//! **Deliberate non-adoption**: OpenSSH's `session_bind_attempted` poisoning
//! (a failed bind hides destination-constrained keys from later listing on
//! that socket). The identities answer here is filtered by grant coverage,
//! not bind state, and a client that sends a failing bind and then signs
//! unbound is indistinguishable from one that never bound — which the grant's
//! `allow_unbound_destination` already governs.
//!
//! At sign time ([`ConnectionState::resolve_destination`]) the two channels
//! are co-equal proofs: a userauth blob on a bound connection must carry the
//! bound session id (else `BindSessionMismatch`) and, if hostbound, the bound
//! host key (else `DestinationDisagreement`); an SSHSIG blob on a bound
//! connection is refused — defense in depth, stricter than OpenSSH, and no
//! real flow reaches it (`ssh-keygen -Y sign` opens a fresh, unbound
//! connection).

use core::fmt;

use zeroize::Zeroizing;

use crate::fingerprint::Fingerprint;
use crate::hostkey::{HostKey, HostKeyError, VerifyError};
use crate::message::reply;
use crate::tbs::{MAX_SESSION_ID_LEN, Tbs};
use crate::wire::{Reader, WireError};

/// The four fields of a session-bind, structurally parsed and nothing more.
/// Debug redacts all three unverified byte fields.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RawBind<'a> {
    /// The host key blob, unparsed.
    pub host_key_blob: &'a [u8],
    /// The session identifier.
    pub session_id: &'a [u8],
    /// The signature blob, unparsed.
    pub signature: &'a [u8],
    /// The forwarding byte as sent; any nonzero value is forwarding.
    pub is_forwarding: u8,
}

impl fmt::Debug for RawBind<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RawBind")
            .field("host_key_blob_len", &self.host_key_blob.len())
            .field("session_id_len", &self.session_id.len())
            .field("signature_len", &self.signature.len())
            .field("is_forwarding", &self.is_forwarding)
            .finish()
    }
}

/// Split a session-bind payload (the bytes after the extension name) into
/// its four fields, refusing anything left over.
pub fn parse_session_bind(payload: &[u8]) -> Result<RawBind<'_>, WireError> {
    let mut reader = Reader::new(payload);
    let host_key_blob = reader.read_string()?;
    let session_id = reader.read_string()?;
    let signature = reader.read_string()?;
    let is_forwarding = reader.read_u8()?;
    reader.finish()?;
    Ok(RawBind {
        host_key_blob,
        session_id,
        signature,
        is_forwarding,
    })
}

/// Why a session-bind was refused, in refusal order. Every variant is an
/// audit reason; the reply byte is [`BindRefusal::reply_code`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BindRefusal {
    /// The connection is already tainted; nothing on it is served.
    #[error("connection tainted")]
    Tainted,
    /// The four fields did not parse, or bytes trailed them. No state change.
    #[error("malformed session-bind: {0}")]
    Malformed(WireError),
    /// `is_forwarding` was set: the connection is now tainted.
    #[error("forwarding bind: connection tainted")]
    Forwarding,
    /// The session id is empty.
    #[error("empty session id")]
    SessionIdEmpty,
    /// The session id exceeds `AGENT_MAX_SID_LEN`.
    #[error("session id of {len} byte(s) exceeds the 128-byte cap")]
    SessionIdTooLong {
        /// The refused length.
        len: usize,
    },
    /// The host key was refused.
    #[error("host key: {0}")]
    HostKey(HostKeyError),
    /// The signature was refused — [`VerifyError`] keeps "cannot check"
    /// apart from "does not verify".
    #[error("signature: {0}")]
    Signature(VerifyError),
    /// A verified bind is already recorded on this connection.
    #[error("connection already bound")]
    AlreadyBound,
}

impl BindRefusal {
    /// The reply byte: `SSH_AGENT_EXTENSION_FAILURE` for a supported
    /// extension that failed — OpenSSH's `send_status_generic`, including a
    /// body that did not parse — and plain `SSH_AGENT_FAILURE` on a tainted
    /// connection, where every request answers the same way.
    pub fn reply_code(self) -> u8 {
        match self {
            Self::Tainted => reply::FAILURE,
            _ => reply::EXTENSION_FAILURE,
        }
    }

    /// The audit-facing name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tainted => "tainted",
            Self::Malformed(_) => "bind_malformed",
            Self::Forwarding => "bind_forwarding",
            Self::SessionIdEmpty => "bind_session_id_empty",
            Self::SessionIdTooLong { .. } => "bind_session_id_too_long",
            Self::HostKey(e) => e.as_str(),
            Self::Signature(VerifyError::Invalid) => "bind_signature_invalid",
            Self::Signature(_) => "bind_signature_unsupported",
            Self::AlreadyBound => "already_bound",
        }
    }
}

/// A bind whose host-key signature over the session id verified.
#[derive(Clone, PartialEq, Eq)]
pub struct VerifiedBind {
    /// The bound host key's fingerprint — the destination.
    pub host_key_fp: Fingerprint,
    /// The bound session identifier, which a userauth blob must repeat. Held
    /// for the connection's life, so it zeroizes when the connection drops:
    /// the session id is the live session's exchange hash, custodied as the
    /// SIGN_REQUEST that repeats it is.
    pub session_id: Zeroizing<Vec<u8>>,
}

impl fmt::Debug for VerifiedBind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VerifiedBind")
            .field("host_key_fp", &self.host_key_fp)
            .field("session_id_len", &self.session_id.len())
            .finish()
    }
}

/// The last bind attempt on a connection, for audit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindOutcome {
    /// The bind verified and was recorded.
    Verified,
    /// The bind was refused for this reason.
    Refused(BindRefusal),
}

/// One agent connection's destination state. Never shared across
/// connections or sandboxes (PRD decision 6).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConnectionState {
    verified_bind: Option<VerifiedBind>,
    bind_attempt: Option<BindOutcome>,
    /// The last bind attempt's decoded forwarding flag; `None` when its
    /// fields did not decode completely, whatever the refusal.
    bind_forwarding: Option<bool>,
    tainted: bool,
}

/// How a signature's destination was established.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundBy {
    /// The hostbound blob and a verified bind, agreeing.
    Both,
    /// A verified bind whose session id the blob repeats.
    SessionBind,
    /// The hostbound blob's host key alone.
    Hostbound,
    /// Nothing proved a destination (or the blob is SSHSIG, which has none).
    None,
}

impl BoundBy {
    /// The audit-facing name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Both => "both",
            Self::SessionBind => "session_bind",
            Self::Hostbound => "hostbound",
            Self::None => "none",
        }
    }
}

/// What the connection proved about a signature's destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination {
    /// The proved host key, or `None` when nothing proved one — the grant's
    /// `allow_unbound_destination` then decides.
    pub host_key_fp: Option<Fingerprint>,
    /// Which channel(s) proved it.
    pub bound_by: BoundBy,
}

/// Why a signature request was refused by the connection's state before any
/// grant was consulted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DestinationRefusal {
    /// The connection is tainted.
    #[error("connection tainted")]
    Tainted,
    /// The blob's session id is not the bound one.
    #[error("session id differs from the bound session")]
    BindSessionMismatch,
    /// The hostbound host key is not the bound host key.
    #[error("hostbound host key differs from the bound host key")]
    DestinationDisagreement,
    /// An SSHSIG request on a connection that announced a session.
    #[error("non-userauth request on a bound connection")]
    BoundConnectionNonUserauth,
}

impl DestinationRefusal {
    /// The audit-facing name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tainted => "tainted",
            Self::BindSessionMismatch => "bind_session_mismatch",
            Self::DestinationDisagreement => "destination_disagreement",
            Self::BoundConnectionNonUserauth => "bound_connection_non_userauth",
        }
    }
}

impl ConnectionState {
    /// A fresh connection: unbound, untainted.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether every request on this connection is refused.
    pub fn tainted(&self) -> bool {
        self.tainted
    }

    /// The recorded bind, if one verified.
    pub fn verified_bind(&self) -> Option<&VerifiedBind> {
        self.verified_bind.as_ref()
    }

    /// The last bind attempt's outcome, for audit.
    pub fn bind_attempt(&self) -> Option<BindOutcome> {
        self.bind_attempt
    }

    /// The forwarding flag the last bind attempt carried, for audit — the
    /// wire's own statement of intent, recorded even when the attempt was
    /// refused before its fields were judged (a tainted connection).
    pub fn bind_forwarding(&self) -> Option<bool> {
        self.bind_forwarding
    }

    /// Apply a `session-bind@openssh.com` payload (the bytes after the
    /// extension name) in the pinned refusal order.
    pub fn apply_bind(&mut self, payload: &[u8]) -> Result<(), BindRefusal> {
        let outcome = self.judge_bind(payload);
        self.bind_attempt = Some(match outcome {
            Ok(()) => BindOutcome::Verified,
            Err(refusal) => BindOutcome::Refused(refusal),
        });
        outcome
    }

    fn judge_bind(&mut self, payload: &[u8]) -> Result<(), BindRefusal> {
        // Parse once, before the refusal order: the flag is observed for
        // audit whatever the outcome, and the order itself is unchanged
        // (a tainted connection is refused before a malformed payload is).
        let parsed = parse_session_bind(payload);
        self.bind_forwarding = parsed.as_ref().ok().map(|raw| raw.is_forwarding != 0);
        if self.tainted {
            return Err(BindRefusal::Tainted);
        }
        let raw = parsed.map_err(BindRefusal::Malformed)?;
        if raw.is_forwarding != 0 {
            self.tainted = true;
            return Err(BindRefusal::Forwarding);
        }
        if raw.session_id.is_empty() {
            return Err(BindRefusal::SessionIdEmpty);
        }
        if raw.session_id.len() > MAX_SESSION_ID_LEN {
            return Err(BindRefusal::SessionIdTooLong {
                len: raw.session_id.len(),
            });
        }
        let host_key = HostKey::parse(raw.host_key_blob).map_err(BindRefusal::HostKey)?;
        host_key
            .verify(raw.signature, raw.session_id)
            .map_err(BindRefusal::Signature)?;
        if self.verified_bind.is_some() {
            return Err(BindRefusal::AlreadyBound);
        }
        self.verified_bind = Some(VerifiedBind {
            host_key_fp: host_key.fingerprint().clone(),
            session_id: Zeroizing::new(raw.session_id.to_vec()),
        });
        Ok(())
    }

    /// Judge a parsed to-be-signed blob against this connection: which
    /// destination, if any, was proved, and by which channel.
    pub fn resolve_destination(&self, tbs: &Tbs<'_>) -> Result<Destination, DestinationRefusal> {
        if self.tainted {
            return Err(DestinationRefusal::Tainted);
        }
        match tbs {
            Tbs::Userauth {
                session_id,
                host_key,
                ..
            } => {
                let hostbound = host_key.as_ref().map(|k| k.fingerprint().clone());
                match &self.verified_bind {
                    Some(bind) => {
                        if bind.session_id[..] != **session_id {
                            return Err(DestinationRefusal::BindSessionMismatch);
                        }
                        if let Some(hb) = &hostbound
                            && *hb != bind.host_key_fp
                        {
                            return Err(DestinationRefusal::DestinationDisagreement);
                        }
                        Ok(Destination {
                            host_key_fp: Some(bind.host_key_fp.clone()),
                            bound_by: if hostbound.is_some() {
                                BoundBy::Both
                            } else {
                                BoundBy::SessionBind
                            },
                        })
                    }
                    None => Ok(Destination {
                        bound_by: if hostbound.is_some() {
                            BoundBy::Hostbound
                        } else {
                            BoundBy::None
                        },
                        host_key_fp: hostbound,
                    }),
                }
            }
            Tbs::Sshsig { .. } => {
                if self.verified_bind.is_some() {
                    return Err(DestinationRefusal::BoundConnectionNonUserauth);
                }
                Ok(Destination {
                    host_key_fp: None,
                    bound_by: BoundBy::None,
                })
            }
        }
    }
}
