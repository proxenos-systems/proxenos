// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! P3-6 — the verdict adapter: one parsed `SIGN_REQUEST` as the grant plane's
//! `ClassOperation::SshSigning` sees it.
//!
//! The grant question ("may this seat sign with this key, for this requester,
//! to this destination?") is answered by `proxenos_grants::verify` — one
//! verify path shared with the mesh SSH admission gate and the hosted-egress
//! arm (ADR 0029 decision 3). The daemon door (gortyn/3.2) owns that call: it
//! runs `signing_verdict`, which spawn-isolates `GrantPlane::verify`, writes
//! the `grant.*` rows and collapses `audit` posture to Sign. This crate hands
//! that door exactly the two pieces it cannot derive from bytes it never sees
//! — the signing key's fingerprint and a `SignKind` — and does not build the
//! `ClassOperation` itself: the `requester` is the daemon's (a `SelfSeat`
//! this phase, a `Peer` at phase 4, no crate change), and a
//! `class_operation(requester)` method here would have no caller.
//!
//! [`SignContext`] is the OWNED record of one parsed request. It is built from
//! the to-be-signed blob ([`SignContext::from_tbs`]) while that blob's borrow
//! of the frame is still live — `Tbs` and `proxenos_grants::SignKind` both
//! borrow the payload and cannot outlive the frame — so a refusal row carries
//! the parsed context (the key, the kind, the user, the namespace, the
//! destination, how it was bound) exactly as the PRD's audit section asks,
//! not only an admitted one. The daemon reads [`SignContext::key_fp`] and
//! [`SignContext::sign_kind`]; every other field is for the audit row.
//!
//! The destination arrives in two steps because it is the connection's to
//! prove, not the blob's: [`SignContext::from_tbs`] records what the blob
//! alone carries (a hostbound host key), and [`SignContext::set_destination`]
//! fills the resolved destination once
//! [`crate::session_bind::ConnectionState::resolve_destination`] has weighed
//! the blob against any verified `session-bind`. A context read before
//! `set_destination` names no destination — never a stale or assumed one.

use proxenos_grants::SignKind;

use crate::fingerprint::Fingerprint;
use crate::session_bind::{BindOutcome, BoundBy, Destination};
use crate::tbs::{Tbs, UserauthMethod};

/// Which signing kind a context carries — the discriminant that decides which
/// [`SignKind`] arm [`SignContext::sign_kind`] fills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignKindTag {
    /// An SSH userauth signature.
    Userauth,
    /// An SSHSIG (detached) signature.
    Sshsig,
}

/// One parsed `SIGN_REQUEST`, owned, ready for the grant plane and the audit
/// row. Built by [`Self::from_tbs`]; the destination is filled by
/// [`Self::set_destination`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignContext {
    /// The signing key's `SHA256:` fingerprint — what the grant covers, and
    /// the first field the daemon's door takes.
    pub key_fp: Fingerprint,
    /// Whether a grant covered [`Self::key_fp`]. `false` from
    /// [`Self::from_tbs`]; the driver sets it from its coverage read before
    /// any refusal can carry the context, so a destination-refusal row never
    /// says "covered" of a key no grant names. Recorded, never a substitute
    /// for the plane's verdict.
    pub key_covered: bool,
    /// Userauth or SSHSIG.
    pub kind: SignKindTag,
    /// The userauth method, or `None` for SSHSIG.
    pub method: Option<UserauthMethod>,
    /// The remote username (userauth only), bounded at
    /// `proxenos_grants::binding::BINDING_MAX_STRING_BYTES` where it was
    /// parsed.
    pub user: Option<String>,
    /// The host key the hostbound blob named, if any — proof the blob itself
    /// carried, before the connection weighed in.
    pub hostbound_fp: Option<Fingerprint>,
    /// The resolved destination fingerprint, filled by
    /// [`Self::set_destination`]. `None` until then, and `None` when nothing
    /// proved a destination.
    pub dest_hostkey_fp: Option<Fingerprint>,
    /// How the destination was proved, filled by [`Self::set_destination`].
    pub bound_by: Option<BoundBy>,
    /// The SSHSIG namespace (SSHSIG only), bounded like [`Self::user`].
    pub namespace: Option<String>,
    /// The connection's last bind attempt, for the audit row — what tells
    /// "the client bound", "its bind was refused because X" and "it never
    /// bound" apart.
    pub bind_attempt: Option<BindOutcome>,
    /// Whether the connection was tainted when this request arrived. Always
    /// `false` in a context the driver built: [`crate::connection::Connection`]
    /// answers a tainted connection before any request is parsed (the row's
    /// reason is `tainted`, with no context). Set only through the direct
    /// [`crate::session_bind::ConnectionState::resolve_destination`] API.
    pub tainted: bool,
}

impl SignContext {
    /// Record one parsed to-be-signed blob against a connection's state. Reads
    /// only the blob and the connection's audit-facing bits; the destination
    /// is [`Self::set_destination`]'s to fill.
    pub fn from_tbs(
        tbs: &Tbs<'_>,
        key_fp: Fingerprint,
        state_tainted: bool,
        bind_attempt: Option<BindOutcome>,
    ) -> Self {
        let (kind, method, user, hostbound_fp, namespace) = match tbs {
            Tbs::Userauth {
                user,
                method,
                host_key,
                ..
            } => (
                SignKindTag::Userauth,
                Some(*method),
                Some((*user).to_owned()),
                host_key.as_ref().map(|k| k.fingerprint().clone()),
                None,
            ),
            Tbs::Sshsig { namespace, .. } => (
                SignKindTag::Sshsig,
                None,
                None,
                None,
                Some((*namespace).to_owned()),
            ),
        };
        Self {
            key_fp,
            key_covered: false,
            kind,
            method,
            user,
            hostbound_fp,
            dest_hostkey_fp: None,
            bound_by: None,
            namespace,
            bind_attempt,
            tainted: state_tainted,
        }
    }

    /// Fill the resolved destination — the connection's answer, not the
    /// blob's.
    pub fn set_destination(&mut self, dest: &Destination) {
        self.dest_hostkey_fp = dest.host_key_fp.clone();
        self.bound_by = Some(dest.bound_by);
    }

    /// The grant plane's view of this request. The daemon's door takes this
    /// and [`Self::key_fp`] and builds the `ClassOperation` itself.
    ///
    /// `dest_hostkey_fp` is passed only from [`Self::dest_hostkey_fp`] — the
    /// RESOLVED destination — never from [`Self::hostbound_fp`]: the binding
    /// treats this field as cryptographic proof, and an unverified hostbound
    /// assertion is not proof until the connection has weighed it.
    pub fn sign_kind(&self) -> SignKind<'_> {
        match self.kind {
            SignKindTag::Userauth => SignKind::Userauth {
                user: self.user.as_deref().unwrap_or_default(),
                dest_hostkey_fp: self.dest_hostkey_fp.as_ref().map(Fingerprint::as_str),
            },
            SignKindTag::Sshsig => SignKind::Sshsig {
                namespace: self.namespace.as_deref().unwrap_or_default(),
            },
        }
    }
}
