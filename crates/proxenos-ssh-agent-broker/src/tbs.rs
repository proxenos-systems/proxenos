// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! P3-3 — the to-be-signed grammars (PRD decision 3): proxd never signs
//! opaque bytes.
//!
//! A `SIGN_REQUEST` carries `string key_blob, string data, uint32 flags`. The
//! `data` must be one of exactly two things, each parsed to the last byte:
//!
//! - an SSH userauth request (RFC 4252 §7, OpenSSH's `parse_userauth_request`):
//!   `string session_id, byte 50, string user, string "ssh-connection",
//!   string method, bool TRUE, string algorithm, string public_key`, where
//!   `method` is `publickey` or `publickey-hostbound-v00@openssh.com` — the
//!   latter appending `string server_host_key`, the destination inside the
//!   signed bytes;
//! - an SSHSIG signed-data blob (`PROTOCOL.sshsig`): `byte[6] "SSHSIG",
//!   string namespace, string reserved, string hash_algorithm, string
//!   H(message)`.
//!
//! Every check OpenSSH's agent makes on a destination-constrained key is made
//! here on every key: the public key inside the blob is byte-equal to the key
//! the request names; the algorithm string names that key's type; the
//! session id is non-empty and within `AGENT_MAX_SID_LEN`; nothing trails the
//! last field. Two checks are stricter than OpenSSH, named: SSHSIG's
//! `reserved` must be empty (the spec says ignore it; every producer writes
//! empty; free bytes inside a signed payload are exactly what this module
//! exists to refuse), and the `flags` word is constrained — an `ssh-rsa` key
//! must ask for `rsa-sha2-256` (2) or `rsa-sha2-512` (4), every other key
//! must send 0 — because OpenSSH's agent answers any other value on an RSA
//! key with a SHA-1 `ssh-rsa` signature over sandbox-shaped bytes, and no
//! modern client sends one. A third stricter check: the userauth `user` and
//! the SSHSIG `namespace` are refused above
//! [`proxenos_grants::binding::BINDING_MAX_STRING_BYTES`] (128 bytes) — a
//! grant cannot name a longer one, so the bound refuses nothing a grant
//! could authorize by name, only what `any_user` would admit blind, and
//! every audit row 3.2 writes from a parsed context is bounded where it
//! enters. The grammar's envelope is stricter in the small too: bytes after
//! the `flags` word, a `user` that is empty / NUL-terminated / not UTF-8, a
//! `pkalg` naming another curve, and a to-be-signed session id over 128
//! bytes are each refused where OpenSSH reads on (the whole named set and
//! what loosening each would cost: `docs/future/0105`).
//!
//! Certificates are refused typed at both places a key blob appears (the
//! request's key and the blob's public key): OpenSSH fingerprints a
//! certificate as the key it certifies, so hashing the certificate blob would
//! silently match no grant. The certified key is the growth path.

use core::fmt;

use proxenos_grants::binding::BINDING_MAX_STRING_BYTES;

use crate::hostkey::{HostKey, HostKeyError};
use crate::wire::{Reader, WireError};

/// The longest session id accepted — the value of OpenSSH's
/// `AGENT_MAX_SID_LEN`. OpenSSH bounds the session-BIND ids it records only;
/// its over-limit branch in `V_10_3_P1` and the inspected master incorrectly
/// acknowledges success without verifying or recording the bind, where the
/// broker refuses 28 (`docs/future/0105`, item 8). `parse_userauth_request`
/// checks the to-be-signed id for emptiness alone.
/// On a bound connection an over-cap id could match no bind and
/// would also fail destination resolution. On an unbound connection this
/// cap independently prevents the request reaching the grant check, whether
/// the hostbound blob alone proves a destination or the request has none
/// (`docs/future/0105`).
pub const MAX_SESSION_ID_LEN: usize = 128;

/// `SSH_MSG_USERAUTH_REQUEST`.
const USERAUTH_REQUEST: u8 = 50;
const SSHSIG_MAGIC: &[u8; 6] = b"SSHSIG";
const CERT_SUFFIX: &[u8] = b"-cert-v01@openssh.com";

/// `SSH_AGENT_RSA_SHA2_256`.
pub const FLAG_RSA_SHA2_256: u32 = 2;
/// `SSH_AGENT_RSA_SHA2_512`.
pub const FLAG_RSA_SHA2_512: u32 = 4;

/// A `SIGN_REQUEST` payload, split but not yet judged.
/// Both byte fields are still arbitrary client input; Debug redacts them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SignRequest<'a> {
    /// The public key the client wants a signature from, as the wire
    /// carried it. Never parsed beyond its algorithm name: it is hashed for
    /// the grant match and forwarded.
    pub key_blob: &'a [u8],
    /// The bytes to be signed.
    pub data: &'a [u8],
    /// The request flags, forwarded verbatim once [`parse_tbs`] admits them.
    pub flags: u32,
}

impl fmt::Debug for SignRequest<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignRequest")
            .field("key_blob_len", &self.key_blob.len())
            .field("data_len", &self.data.len())
            .field("flags", &self.flags)
            .finish()
    }
}

/// Split a `SIGN_REQUEST` payload into its three fields.
pub fn parse_sign_request(payload: &[u8]) -> Result<SignRequest<'_>, TbsError> {
    let mut reader = Reader::new(payload);
    let key_blob = reader.read_string().map_err(TbsError::Wire)?;
    let data = reader.read_string().map_err(TbsError::Wire)?;
    let flags = reader.read_u32().map_err(TbsError::Wire)?;
    reader.finish().map_err(TbsError::Wire)?;
    Ok(SignRequest {
        key_blob,
        data,
        flags,
    })
}

/// The userauth method a to-be-signed blob names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserauthMethod {
    /// `publickey` — no host key in the signed bytes (pre-8.9 clients, and
    /// every client talking to a server that does not offer the hostbound
    /// method, git front ends included).
    Publickey,
    /// `publickey-hostbound-v00@openssh.com` — the server host key rides
    /// inside the signed bytes.
    PublickeyHostbound,
}

/// The digest an SSHSIG blob names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SshsigHash {
    /// `sha256`, a 32-byte digest.
    Sha256,
    /// `sha512`, a 64-byte digest.
    Sha512,
}

impl SshsigHash {
    /// The digest length the blob must carry.
    pub fn digest_len(self) -> usize {
        match self {
            Self::Sha256 => 32,
            Self::Sha512 => 64,
        }
    }
}

/// A to-be-signed blob that parsed to its last byte.
/// Debug preserves the parsed context but redacts the session id and digest.
#[derive(Clone, PartialEq, Eq)]
pub enum Tbs<'a> {
    /// An SSH userauth request.
    Userauth {
        /// The session identifier — the exchange hash of the connection this
        /// signature authenticates. A session-bind must name the same one.
        session_id: &'a [u8],
        /// The remote username.
        user: &'a str,
        /// Which method — and so whether `host_key` can be present.
        method: UserauthMethod,
        /// The public-key algorithm string, consistent with the key.
        algorithm: &'a str,
        /// The server host key, present iff hostbound: a destination proved
        /// by the signed bytes themselves. Boxed: a parsed key is large next
        /// to the SSHSIG arm.
        host_key: Option<Box<HostKey>>,
    },
    /// An SSHSIG signed-data blob. It opens no session and so has no
    /// destination on any client; the namespace is its whole context.
    Sshsig {
        /// The namespace, e.g. `git`.
        namespace: &'a str,
        /// The digest algorithm named.
        hash: SshsigHash,
        /// `H(message)`, of the named algorithm's length.
        digest: &'a [u8],
    },
}

impl fmt::Debug for Tbs<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Userauth {
                session_id,
                user,
                method,
                algorithm,
                host_key,
            } => f
                .debug_struct("Userauth")
                .field("session_id_len", &session_id.len())
                .field("user", user)
                .field("method", method)
                .field("algorithm", algorithm)
                .field("host_key", host_key)
                .finish(),
            Self::Sshsig {
                namespace,
                hash,
                digest,
            } => f
                .debug_struct("Sshsig")
                .field("namespace", namespace)
                .field("hash", hash)
                .field("digest_len", &digest.len())
                .finish(),
        }
    }
}

/// Why a `SIGN_REQUEST` was refused before any policy question was asked.
/// Every variant is an audit reason; none carries the bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TbsError {
    /// A field did not decode, or bytes trailed the grammar.
    #[error("malformed: {0}")]
    Wire(WireError),
    /// The request's key, or the public key inside the blob, is a
    /// certificate.
    #[error("certificate keys are not supported")]
    CertificateKey,
    /// The flags word is not the one this key type must send.
    #[error("unsupported flags {flags:#x} for this key type")]
    UnsupportedFlags {
        /// The refused word.
        flags: u32,
    },
    /// The session id is empty.
    #[error("empty session id")]
    SessionIdEmpty,
    /// The session id exceeds `AGENT_MAX_SID_LEN`.
    #[error("session id of {len} byte(s) exceeds the 128-byte cap")]
    SessionIdTooLong {
        /// The refused length.
        len: usize,
    },
    /// The byte after the session id is not `SSH_MSG_USERAUTH_REQUEST`.
    #[error("message type {msg} is not SSH_MSG_USERAUTH_REQUEST")]
    NotUserauthRequest {
        /// The byte found.
        msg: u8,
    },
    /// The user name is empty, not UTF-8, or contains a NUL.
    #[error("invalid user name")]
    InvalidUser,
    /// The user name exceeds `BINDING_MAX_STRING_BYTES` — longer than any
    /// grant could name.
    #[error(
        "user name of {len} byte(s) exceeds the {} cap",
        BINDING_MAX_STRING_BYTES
    )]
    UserTooLong {
        /// The refused length.
        len: usize,
    },
    /// The service is not `ssh-connection`.
    #[error("service is not ssh-connection")]
    ServiceNotSshConnection,
    /// Neither `publickey` nor `publickey-hostbound-v00@openssh.com`.
    #[error("unknown userauth method")]
    UnknownMethod,
    /// The `sig-follows` byte is not exactly 1.
    #[error("signature-follows byte {byte} is not 1")]
    SignatureFlagNotOne {
        /// The byte found.
        byte: u8,
    },
    /// The algorithm string is empty or not UTF-8.
    #[error("invalid algorithm string")]
    InvalidAlgorithm,
    /// The algorithm string does not name the key's type.
    #[error("algorithm string does not match the key")]
    AlgorithmKeyMismatch,
    /// The public key inside the blob is not the key the request named.
    #[error("public key in the blob is not the requested key")]
    PublicKeyMismatch,
    /// The hostbound host key was refused.
    #[error("host key: {0}")]
    HostKey(HostKeyError),
    /// SSHSIG: the namespace is empty, not UTF-8, or contains a NUL.
    #[error("invalid SSHSIG namespace")]
    InvalidNamespace,
    /// SSHSIG: the namespace exceeds `BINDING_MAX_STRING_BYTES`.
    #[error(
        "SSHSIG namespace of {len} byte(s) exceeds the {} cap",
        BINDING_MAX_STRING_BYTES
    )]
    NamespaceTooLong {
        /// The refused length.
        len: usize,
    },
    /// SSHSIG: the reserved field is not empty.
    #[error("SSHSIG reserved field carries {len} byte(s)")]
    ReservedNotEmpty {
        /// The refused length.
        len: usize,
    },
    /// SSHSIG: a hash algorithm other than `sha256` / `sha512`.
    #[error("unknown SSHSIG hash algorithm")]
    UnknownHashAlgorithm,
    /// SSHSIG: the digest is not the named algorithm's length.
    #[error("SSHSIG digest of {got} byte(s), expected {expected}")]
    DigestLength {
        /// The length the algorithm requires.
        expected: usize,
        /// The length found.
        got: usize,
    },
}

impl TbsError {
    /// The append-only audit detail. `Wire(_)` collapses to `wire`; a host-key
    /// sub-error relays the four-way [`HostKeyError`] split.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Wire(_) => "wire",
            Self::CertificateKey => "certificate_key",
            Self::UnsupportedFlags { .. } => "unsupported_flags",
            Self::SessionIdEmpty => "session_id_empty",
            Self::SessionIdTooLong { .. } => "session_id_too_long",
            Self::NotUserauthRequest { .. } => "not_userauth_request",
            Self::InvalidUser => "invalid_user",
            Self::UserTooLong { .. } => "user_too_long",
            Self::ServiceNotSshConnection => "service_not_ssh_connection",
            Self::UnknownMethod => "unknown_method",
            Self::SignatureFlagNotOne { .. } => "signature_flag_not_one",
            Self::InvalidAlgorithm => "invalid_algorithm",
            Self::AlgorithmKeyMismatch => "algorithm_key_mismatch",
            Self::PublicKeyMismatch => "public_key_mismatch",
            Self::HostKey(e) => e.as_str(),
            Self::InvalidNamespace => "invalid_namespace",
            Self::NamespaceTooLong { .. } => "namespace_too_long",
            Self::ReservedNotEmpty { .. } => "reserved_not_empty",
            Self::UnknownHashAlgorithm => "unknown_hash_algorithm",
            Self::DigestLength { .. } => "digest_length",
        }
    }
}

/// A key blob's leading algorithm name, the only part of a user key this
/// broker reads.
fn key_algorithm_name(blob: &[u8]) -> Result<&[u8], TbsError> {
    let name = Reader::new(blob).read_string().map_err(TbsError::Wire)?;
    if name.ends_with(CERT_SUFFIX) {
        return Err(TbsError::CertificateKey);
    }
    Ok(name)
}

/// Why [`text`] refused: too long for any grant to name, or otherwise not a
/// grant-shaped string. Kept apart so the caller can name `*TooLong`.
enum TextError {
    /// Longer than `BINDING_MAX_STRING_BYTES`.
    TooLong(usize),
    /// Empty, not UTF-8, or contains a scalar the grant format cannot render.
    Invalid,
}

/// A non-empty UTF-8 string with the grant format's renderable scalars and within
/// [`BINDING_MAX_STRING_BYTES`] — what OpenSSH's `cstring` reads admit,
/// narrowed to what a grant field can equal. The length bound is checked
/// first, so an over-long field is named as such however else it is shaped.
fn text(bytes: &[u8]) -> Result<&str, TextError> {
    if bytes.len() > BINDING_MAX_STRING_BYTES {
        return Err(TextError::TooLong(bytes.len()));
    }
    if bytes.is_empty() || bytes.contains(&0) {
        return Err(TextError::Invalid);
    }
    let value = core::str::from_utf8(bytes).map_err(|_| TextError::Invalid)?;
    if !proxenos_grants::binding::request_string_is_renderable(value) {
        return Err(TextError::Invalid);
    }
    Ok(value)
}

/// Judge a `SIGN_REQUEST`: the key's admissibility, the flags rule, and the
/// to-be-signed grammar — in that order, so the reason a refusal names is the
/// first rule the request broke.
pub fn parse_tbs<'a>(request: &SignRequest<'a>) -> Result<Tbs<'a>, TbsError> {
    let key_name = key_algorithm_name(request.key_blob)?;
    let rsa = key_name == b"ssh-rsa";
    let flags_ok = if rsa {
        request.flags == FLAG_RSA_SHA2_256 || request.flags == FLAG_RSA_SHA2_512
    } else {
        request.flags == 0
    };
    if !flags_ok {
        return Err(TbsError::UnsupportedFlags {
            flags: request.flags,
        });
    }
    if request.data.starts_with(SSHSIG_MAGIC) {
        parse_sshsig(&request.data[SSHSIG_MAGIC.len()..])
    } else {
        parse_userauth(request, key_name)
    }
}

fn parse_userauth<'a>(request: &SignRequest<'a>, key_name: &[u8]) -> Result<Tbs<'a>, TbsError> {
    let mut reader = Reader::new(request.data);
    let session_id = reader.read_string().map_err(TbsError::Wire)?;
    if session_id.is_empty() {
        return Err(TbsError::SessionIdEmpty);
    }
    if session_id.len() > MAX_SESSION_ID_LEN {
        return Err(TbsError::SessionIdTooLong {
            len: session_id.len(),
        });
    }
    let msg = reader.read_u8().map_err(TbsError::Wire)?;
    if msg != USERAUTH_REQUEST {
        return Err(TbsError::NotUserauthRequest { msg });
    }
    let user = text(reader.read_string().map_err(TbsError::Wire)?).map_err(|e| match e {
        TextError::TooLong(len) => TbsError::UserTooLong { len },
        TextError::Invalid => TbsError::InvalidUser,
    })?;
    let service = reader.read_string().map_err(TbsError::Wire)?;
    if service != b"ssh-connection" {
        return Err(TbsError::ServiceNotSshConnection);
    }
    let method = match reader.read_string().map_err(TbsError::Wire)? {
        b"publickey" => UserauthMethod::Publickey,
        b"publickey-hostbound-v00@openssh.com" => UserauthMethod::PublickeyHostbound,
        _ => return Err(TbsError::UnknownMethod),
    };
    let sig_follows = reader.read_u8().map_err(TbsError::Wire)?;
    if sig_follows != 1 {
        return Err(TbsError::SignatureFlagNotOne { byte: sig_follows });
    }
    let algorithm_bytes = reader.read_string().map_err(TbsError::Wire)?;
    let algorithm = text(algorithm_bytes).map_err(|_| TbsError::InvalidAlgorithm)?;
    // Stricter than OpenSSH's `sshkey_type_from_name(pkalg) !=
    // expected_key->type`, which compares key TYPES — the three ECDSA curve
    // names collapse to one type there, so an ECDSA key signs a blob naming
    // another curve. Here the three RSA signature names all name an RSA key;
    // every other key is named by exactly its own algorithm string
    // (`docs/future/0105`).
    let names_key = if key_name == b"ssh-rsa" {
        matches!(
            algorithm_bytes,
            b"ssh-rsa" | b"rsa-sha2-256" | b"rsa-sha2-512"
        )
    } else {
        algorithm_bytes == key_name
    };
    if !names_key {
        return Err(TbsError::AlgorithmKeyMismatch);
    }
    let public_key = reader.read_string().map_err(TbsError::Wire)?;
    // A certificate here with a plain key in the request is OpenSSH's
    // cert-in-a-file path; it is refused as a certificate, not as a mismatch.
    key_algorithm_name(public_key)?;
    if public_key != request.key_blob {
        return Err(TbsError::PublicKeyMismatch);
    }
    let host_key = match method {
        UserauthMethod::Publickey => None,
        UserauthMethod::PublickeyHostbound => {
            let blob = reader.read_string().map_err(TbsError::Wire)?;
            Some(Box::new(HostKey::parse(blob).map_err(TbsError::HostKey)?))
        }
    };
    reader.finish().map_err(TbsError::Wire)?;
    Ok(Tbs::Userauth {
        session_id,
        user,
        method,
        algorithm,
        host_key,
    })
}

fn parse_sshsig(after_magic: &[u8]) -> Result<Tbs<'_>, TbsError> {
    let mut reader = Reader::new(after_magic);
    let namespace = text(reader.read_string().map_err(TbsError::Wire)?).map_err(|e| match e {
        TextError::TooLong(len) => TbsError::NamespaceTooLong { len },
        TextError::Invalid => TbsError::InvalidNamespace,
    })?;
    let reserved = reader.read_string().map_err(TbsError::Wire)?;
    if !reserved.is_empty() {
        return Err(TbsError::ReservedNotEmpty {
            len: reserved.len(),
        });
    }
    let hash = match reader.read_string().map_err(TbsError::Wire)? {
        b"sha256" => SshsigHash::Sha256,
        b"sha512" => SshsigHash::Sha512,
        _ => return Err(TbsError::UnknownHashAlgorithm),
    };
    let digest = reader.read_string().map_err(TbsError::Wire)?;
    if digest.len() != hash.digest_len() {
        return Err(TbsError::DigestLength {
            expected: hash.digest_len(),
            got: digest.len(),
        });
    }
    reader.finish().map_err(TbsError::Wire)?;
    Ok(Tbs::Sshsig {
        namespace,
        hash,
        digest,
    })
}
