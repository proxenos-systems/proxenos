//! Wire-protocol error code strings used in
//! `solenoid_proto::ipc::Error.code`.
//!
//! **APPEND-ONLY.** Per `CLAUDE.md` "Normative invariants", IPC error
//! code strings ship in the wire protocol and clients pattern-match on
//! them. After the first commit that introduces a constant here, it
//! must never be renamed or removed. New codes can be added; existing
//! ones are frozen.

/// First frame on a connection wasn't `OpenSessionRequest`.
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
