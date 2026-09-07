// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! P3-2 — the sandbox-facing message allow-list (PRD decision 2), as a total
//! function over the type byte.
//!
//! Three request types are handled: `REQUEST_IDENTITIES` (11), `SIGN_REQUEST`
//! (13) and `EXTENSION` (27), the last restricted to
//! `session-bind@openssh.com` and `query`. Everything else answers
//! `SSH_AGENT_FAILURE` with a reason that names what was tried — the
//! add/remove family (a sandbox never adds a key to the operator's agent),
//! including the SSH1-era `REMOVE_ALL_RSA_IDENTITIES` (9) that OpenSSH's
//! agent still serves as a wipe and `ssh-add -D` still sends after its
//! modern twin; the smartcard family (refusing PKCS#11 provider loading
//! forecloses the CVE-2023-38408 pattern by construction); lock/unlock; and
//! every byte the protocol does not define. The refusal never looks inside
//! the payload: a forbidden frame's bytes are dropped — and zeroized — unread.
//!
//! Reply codes follow OpenSSH ≥ 10.3 byte for byte (PRD decision 1; `query`
//! and code 28 landed in 10.3, and ≤ 10.2 answers 5 to both): an unknown
//! request type or an unsupported extension *name* is `SSH_AGENT_FAILURE`
//! (5), as `process_message` and `process_extension` answer and as
//! draft-miller-ssh-agent requires; a supported extension that *fails* — a
//! session-bind that does not verify — is `SSH_AGENT_EXTENSION_FAILURE` (28),
//! as `send_status_generic` answers. `query` is answered here, never
//! forwarded upstream: the sandbox learns the broker's capabilities, not the
//! operator's agent's. The 10.3 release's own `ssh-agent.c` (tag
//! `V_10_3_P1`) answers `query` with TWO frames — `process_extension` calls
//! `send_status_generic` unconditionally after `process_ext_query`, so a
//! spurious `SSH_AGENT_SUCCESS` follows the answer — and master's `replied`
//! flag sends one. The broker sends ONE frame, byte-identical to master's;
//! the oracle is `ssh-agent.c` (`V_10_3_P1` wherever the two agree, master
//! for `query`), never a recording of an installed agent.

use crate::framing::encode_frame;
use crate::wire::{Reader, WireError, Writer};

/// Client → agent message numbers (draft-miller-ssh-agent §5.1, plus the one
/// SSH1-era number OpenSSH's agent still dispatches).
pub mod kind {
    /// `SSH_AGENTC_REMOVE_ALL_RSA_IDENTITIES` — the SSH1 wipe (`authfd.h`),
    /// absent from the draft but served by `process_remove_all_identities`
    /// at V_10_3_P1 and master, and sent by `ssh-add -D` after 19.
    pub const REMOVE_ALL_RSA_IDENTITIES: u8 = 9;
    /// `SSH_AGENTC_REQUEST_IDENTITIES`
    pub const REQUEST_IDENTITIES: u8 = 11;
    /// `SSH_AGENTC_SIGN_REQUEST`
    pub const SIGN_REQUEST: u8 = 13;
    /// `SSH_AGENTC_ADD_IDENTITY`
    pub const ADD_IDENTITY: u8 = 17;
    /// `SSH_AGENTC_REMOVE_IDENTITY`
    pub const REMOVE_IDENTITY: u8 = 18;
    /// `SSH_AGENTC_REMOVE_ALL_IDENTITIES`
    pub const REMOVE_ALL_IDENTITIES: u8 = 19;
    /// `SSH_AGENTC_ADD_SMARTCARD_KEY`
    pub const ADD_SMARTCARD_KEY: u8 = 20;
    /// `SSH_AGENTC_REMOVE_SMARTCARD_KEY`
    pub const REMOVE_SMARTCARD_KEY: u8 = 21;
    /// `SSH_AGENTC_LOCK`
    pub const LOCK: u8 = 22;
    /// `SSH_AGENTC_UNLOCK`
    pub const UNLOCK: u8 = 23;
    /// `SSH_AGENTC_ADD_ID_CONSTRAINED`
    pub const ADD_ID_CONSTRAINED: u8 = 25;
    /// `SSH_AGENTC_ADD_SMARTCARD_KEY_CONSTRAINED`
    pub const ADD_SMARTCARD_KEY_CONSTRAINED: u8 = 26;
    /// `SSH_AGENTC_EXTENSION`
    pub const EXTENSION: u8 = 27;
}

/// Agent → client message numbers (draft-miller-ssh-agent §5.1).
pub mod reply {
    /// `SSH_AGENT_FAILURE`
    pub const FAILURE: u8 = 5;
    /// `SSH_AGENT_SUCCESS`
    pub const SUCCESS: u8 = 6;
    /// `SSH_AGENT_IDENTITIES_ANSWER`
    pub const IDENTITIES_ANSWER: u8 = 12;
    /// `SSH_AGENT_SIGN_RESPONSE`
    pub const SIGN_RESPONSE: u8 = 14;
    /// `SSH_AGENT_EXTENSION_FAILURE`
    pub const EXTENSION_FAILURE: u8 = 28;
    /// `SSH_AGENT_EXTENSION_RESPONSE`
    pub const EXTENSION_RESPONSE: u8 = 29;
}

/// The extension name the broker binds destinations from.
pub const SESSION_BIND_EXTENSION: &[u8] = b"session-bind@openssh.com";
/// The extension name the broker answers with its own capability list.
pub const QUERY_EXTENSION: &[u8] = b"query";

/// A defined request type the broker refuses on sight. Named so that a
/// refusal's audit reason says what was attempted, without the payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForbiddenKind {
    /// 9 — the SSH1-era wipe, which OpenSSH still serves as one.
    RemoveAllRsaIdentities,
    /// 17 — would add a key to the operator's agent.
    AddIdentity,
    /// 18 — would remove one.
    RemoveIdentity,
    /// 19 — would remove them all.
    RemoveAllIdentities,
    /// 20 — would load a PKCS#11 provider into the operator's agent.
    AddSmartcardKey,
    /// 21 — the smartcard family's removal.
    RemoveSmartcardKey,
    /// 22 — would lock the operator's agent.
    Lock,
    /// 23 — would unlock it.
    Unlock,
    /// 25 — 17 with constraints.
    AddIdConstrained,
    /// 26 — 20 with constraints.
    AddSmartcardKeyConstrained,
}

impl ForbiddenKind {
    /// The type byte this variant refuses.
    pub fn type_byte(self) -> u8 {
        match self {
            Self::RemoveAllRsaIdentities => kind::REMOVE_ALL_RSA_IDENTITIES,
            Self::AddIdentity => kind::ADD_IDENTITY,
            Self::RemoveIdentity => kind::REMOVE_IDENTITY,
            Self::RemoveAllIdentities => kind::REMOVE_ALL_IDENTITIES,
            Self::AddSmartcardKey => kind::ADD_SMARTCARD_KEY,
            Self::RemoveSmartcardKey => kind::REMOVE_SMARTCARD_KEY,
            Self::Lock => kind::LOCK,
            Self::Unlock => kind::UNLOCK,
            Self::AddIdConstrained => kind::ADD_ID_CONSTRAINED,
            Self::AddSmartcardKeyConstrained => kind::ADD_SMARTCARD_KEY_CONSTRAINED,
        }
    }

    /// The audit-facing name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RemoveAllRsaIdentities => "remove_all_rsa_identities",
            Self::AddIdentity => "add_identity",
            Self::RemoveIdentity => "remove_identity",
            Self::RemoveAllIdentities => "remove_all_identities",
            Self::AddSmartcardKey => "add_smartcard_key",
            Self::RemoveSmartcardKey => "remove_smartcard_key",
            Self::Lock => "lock",
            Self::Unlock => "unlock",
            Self::AddIdConstrained => "add_id_constrained",
            Self::AddSmartcardKeyConstrained => "add_smartcard_key_constrained",
        }
    }
}

/// What the allow-list says about one type byte. Total over `0..=255`: there
/// is no byte this function does not classify.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disposition {
    /// 11 — answered from the identities filter.
    RequestIdentities,
    /// 13 — parsed, judged, and brokered when covered.
    SignRequest,
    /// 27 — handled iff the name is one of the two the broker serves.
    Extension,
    /// A defined type the broker refuses on sight.
    Forbidden(ForbiddenKind),
    /// A byte the protocol does not define (or an agent-to-client number
    /// arriving from the client).
    Unknown(u8),
}

/// Classify a request's type byte.
pub fn classify(type_byte: u8) -> Disposition {
    match type_byte {
        kind::REQUEST_IDENTITIES => Disposition::RequestIdentities,
        kind::SIGN_REQUEST => Disposition::SignRequest,
        kind::EXTENSION => Disposition::Extension,
        kind::REMOVE_ALL_RSA_IDENTITIES => {
            Disposition::Forbidden(ForbiddenKind::RemoveAllRsaIdentities)
        }
        kind::ADD_IDENTITY => Disposition::Forbidden(ForbiddenKind::AddIdentity),
        kind::REMOVE_IDENTITY => Disposition::Forbidden(ForbiddenKind::RemoveIdentity),
        kind::REMOVE_ALL_IDENTITIES => Disposition::Forbidden(ForbiddenKind::RemoveAllIdentities),
        kind::ADD_SMARTCARD_KEY => Disposition::Forbidden(ForbiddenKind::AddSmartcardKey),
        kind::REMOVE_SMARTCARD_KEY => Disposition::Forbidden(ForbiddenKind::RemoveSmartcardKey),
        kind::LOCK => Disposition::Forbidden(ForbiddenKind::Lock),
        kind::UNLOCK => Disposition::Forbidden(ForbiddenKind::Unlock),
        kind::ADD_ID_CONSTRAINED => Disposition::Forbidden(ForbiddenKind::AddIdConstrained),
        kind::ADD_SMARTCARD_KEY_CONSTRAINED => {
            Disposition::Forbidden(ForbiddenKind::AddSmartcardKeyConstrained)
        }
        other => Disposition::Unknown(other),
    }
}

/// The two extensions the broker serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extension {
    /// `session-bind@openssh.com` — the destination channel (P3-4).
    SessionBind,
    /// `query` — answered locally with [`query_response`].
    Query,
}

/// Why an EXTENSION request was refused while parsing its name or body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ExtensionRefusal {
    /// The name string did not parse; no supported extension was identified.
    #[error("malformed extension request: {0}")]
    Malformed(WireError),
    /// The name identified a supported extension, but its body was malformed
    /// (`query` carried bytes after its name). Answers extension failure (28).
    #[error("malformed supported extension body: {0}")]
    MalformedBody(WireError),
    /// A name the broker does not serve. The name itself is attacker text and
    /// is not carried into the reason; its length is.
    #[error("unsupported extension name of {name_len} byte(s)")]
    UnsupportedName {
        /// The length of the refused name.
        name_len: usize,
    },
}

impl ExtensionRefusal {
    /// The append-only detail string for a refused EXTENSION request.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Malformed(_) | Self::MalformedBody(_) => "extension_malformed",
            Self::UnsupportedName { .. } => "unsupported_name",
        }
    }
}

/// Read an EXTENSION payload's name and return the bytes that follow it,
/// which are the extension's own to parse. `query` carries nothing, so bytes
/// after its name are refused rather than ignored.
pub fn parse_extension(payload: &[u8]) -> Result<(Extension, &[u8]), ExtensionRefusal> {
    let mut reader = Reader::new(payload);
    let name = reader.read_string().map_err(ExtensionRefusal::Malformed)?;
    let rest_at = payload.len() - reader.remaining();
    match name {
        SESSION_BIND_EXTENSION => Ok((Extension::SessionBind, &payload[rest_at..])),
        QUERY_EXTENSION => {
            reader.finish().map_err(ExtensionRefusal::MalformedBody)?;
            Ok((Extension::Query, &[]))
        }
        other => Err(ExtensionRefusal::UnsupportedName {
            name_len: other.len(),
        }),
    }
}

/// A body-less reply, framed. These replies are one byte long, so the
/// ceiling cannot refuse them.
fn framed_status(code: u8) -> Vec<u8> {
    encode_frame(code, &[]).expect("a one-byte reply is under the ceiling")
}

/// `SSH_AGENT_FAILURE`, framed — the answer to every refused request type,
/// unsupported extension name, malformed message outside a supported
/// extension's body, tainted connection, and denied signature.
pub fn failure() -> Vec<u8> {
    framed_status(reply::FAILURE)
}

/// `SSH_AGENT_SUCCESS`, framed — the answer to a verified session-bind.
pub fn success() -> Vec<u8> {
    framed_status(reply::SUCCESS)
}

/// `SSH_AGENTC_REQUEST_IDENTITIES`, framed — what the daemon writes upstream
/// to fetch the operator's agent's keys before filtering them. The whole
/// frame is `00 00 00 01 0b`.
pub fn request_identities() -> Vec<u8> {
    encode_frame(kind::REQUEST_IDENTITIES, &[]).expect("a one-byte request is under the ceiling")
}

/// `SSH_AGENT_EXTENSION_FAILURE`, framed — the answer to a supported
/// extension that failed (OpenSSH's `send_status_generic`).
pub fn extension_failure() -> Vec<u8> {
    framed_status(reply::EXTENSION_FAILURE)
}

/// The `query` answer, framed: `EXTENSION_RESPONSE || string "query" ||
/// string "session-bind@openssh.com"` — the first string echoes the
/// extension type, the rest are the supported names, consecutive with no
/// count word, exactly the bytes OpenSSH's `process_ext_query` emits.
/// `query` itself is not listed, as OpenSSH does not list it. This one frame
/// is the whole answer, as master sends it: the 10.3 release's `ssh-agent.c`
/// follows it with a spurious `SSH_AGENT_SUCCESS` (`process_extension`'s
/// unconditional `send_status_generic`), which the broker does not mirror.
pub fn query_response() -> Vec<u8> {
    let mut body = Writer::new();
    body.put_string(QUERY_EXTENSION);
    body.put_string(SESSION_BIND_EXTENSION);
    encode_frame(reply::EXTENSION_RESPONSE, &body.into_bytes())
        .expect("a constant-size reply is under the ceiling")
}
