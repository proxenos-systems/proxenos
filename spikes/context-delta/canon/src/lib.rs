//! proxenos-context-canon — canonical semantic transcript form + BLAKE3
//! msg/chain hashing for the context-delta spike
//! (`docs/spikes/context-delta-transport.md`).
//!
//! Each transcript message is reduced to a canonical semantic form — role plus
//! ordered content parts plus tool-call structure — independent of the client's
//! wire serialization. Each canonical message is hashed with domain separation
//! (`pxn-msg-v0`), and a chain hash accumulates over the sequence
//! (`pxn-chain-v0`, fixed genesis constant). Request-level parameters travel in
//! a per-request envelope and are never part of the chain.
//!
//! The `-v0` domain suffix is the spike marker: a ratified canonical form
//! re-pins `-v0` → `-v1` in the drafted spec (one-way after inference/1 binds).
//!
//! M0 skeleton: domain constants + the JCS encoding seam (open question 1 is
//! JCS-first — RFC 8785 via `serde_jcs`; deterministic CBOR only on evidence).
//! Milestone 1 adds the canonical form, chain hashing, and the committed
//! domain-separation vectors.

/// Domain-separation prefix for a single canonical message hash:
/// `b3("pxn-msg-v0" || enc(msg))`.
pub const MSG_DOMAIN: &[u8] = b"pxn-msg-v0";

/// Domain-separation prefix for the chain accumulator:
/// `b3("pxn-chain-v0" || prev_chain || msg_hash)`.
pub const CHAIN_DOMAIN: &[u8] = b"pxn-chain-v0";

/// RFC 8785 (JCS) canonical encoding of a JSON value.
///
/// This is the one place the spike serializes anything that gets hashed;
/// every canonical form goes through here so the encoding choice stays a
/// single seam (open question 1).
pub fn encode_jcs<T: serde::Serialize>(value: &T) -> Result<Vec<u8>, serde_json::Error> {
    serde_jcs::to_vec(value)
}
