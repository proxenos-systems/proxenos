// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The ssh-agent protocol core for gortyn/phase-3 — the sandbox door, minus
//! every socket.
//!
//! proxd materializes an `SSH_AUTH_SOCK` inside each sandbox and brokers its
//! traffic to the operator's real agent, refusing what the phase-3 PRD's
//! allow-list forbids and checking every signature request against the seat's
//! `ssh-signing` grants. This crate is that broker's protocol and policy core:
//! the frame codec, the message allow-list, the to-be-signed grammars, the
//! `session-bind@openssh.com` verifier and its forwarding taint, and — from
//! gortyn/3.1's second session — the identities filter, the verdict adapter
//! onto `proxenos_grants::ClassOperation::SshSigning`, and an in-process fake
//! upstream. It performs no I/O, holds no key, and knows no daemon type: the
//! daemon door (gortyn/3.2) drives it over bytes.
//!
//! The parser is the attack surface (PRD gate G2), which is why the framing
//! and every grammar are written here rather than taken from a dependency: a
//! codec that can only represent the three permitted request types cannot be
//! talked into representing an ADD_IDENTITY. `ssh-key` is used for exactly the
//! cryptography — parsing a host key, verifying a signature over a session id
//! — and nothing else.
//!
//! References: draft-miller-ssh-agent, OpenSSH `PROTOCOL.agent` and
//! `ssh-agent.c` (whose constants are mirrored here by name), and
//! `PROTOCOL.sshsig`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod connection;
pub mod fingerprint;
pub mod framing;
#[cfg(feature = "generators")]
pub mod generators;
pub mod hostkey;
pub mod identities;
pub mod message;
pub mod session_bind;
pub mod tbs;
pub mod verdict;
pub mod wire;

/// The largest frame `length` accepted or produced — OpenSSH's `AGENT_MAX_LEN`
/// (256 KiB). A header announcing more is a connection-fatal fault, judged
/// from the header alone.
pub const MAX_FRAME_LEN: usize = 256 * 1024;
