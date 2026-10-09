// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Wire-protocol error code strings used in
//! `proxenos_proto::ipc::Error.code`.
//!
//! **APPEND-ONLY.** Per `CLAUDE.md` "Normative invariants", IPC error
//! code strings ship in the wire protocol and clients pattern-match on
//! them. After the first commit that introduces a constant here, it
//! must never be renamed or removed. New codes can be added; existing
//! ones are frozen.

/// The connection was refused before a session existed: its first frame
/// wasn't `OpenSessionRequest`, or it was but the peer's OS identity is not
/// the store's owner (`IdentityError::AutoCreateRefused`).
pub const UNAUTHENTICATED: &str = "unauthenticated";

/// The request was structurally invalid: missing oneof body, an
/// `OpenSessionRequest` on an already-open session, etc.
pub const BAD_REQUEST: &str = "bad_request";

/// The session referenced by the request has expired
/// (`now > expires_at`). Reserved for future use; the 1.6 dispatch
/// loop relies on the client to renew sessions.
pub const SESSION_EXPIRED: &str = "session_expired";

/// The referenced entity (session, user, etc.) does not exist or has
/// been deleted. Distinct from [`BAD_REQUEST`] so clients can
/// distinguish retryable mistakes from missing-entity conditions.
pub const NOT_FOUND: &str = "not_found";

/// The daemon is shutting down. Lets clients distinguish a graceful
/// drain from a crash and back off accordingly.
pub const UNAVAILABLE: &str = "unavailable";

/// Catch-all for unexpected server-side failures. Details are recorded
/// only in tracing — the wire message is intentionally generic.
pub const INTERNAL: &str = "internal";

/// The capability check the daemon attempted on the caller's behalf
/// failed. Either the calling session does not hold a capability that
/// authorizes the requested operation, or the capability the request
/// pointed at does not authorize what was asked. Phase 2 onward.
pub const PERMISSION_DENIED: &str = "permission_denied";

/// The capability addressed by the request was valid at issue time but
/// has since been revoked (or its parent has). Phase 2 onward; distinct
/// from [`NOT_FOUND`] so clients can distinguish "never existed" from
/// "did exist, no longer authorized."
pub const REVOKED: &str = "revoked";
