// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The signed capability envelope (byzantion/3.1 — `future/0022` made real):
//! the wrapper that makes a remote principal's authority non-forgeable when it
//! crosses a node boundary over `proxenos/stoa/1`.
//!
//! An envelope wraps an **opaque** grant encoding (`grant_payload` — this
//! crate never decodes grants and takes no dependency on the capabilities
//! crate) together with issuer + audience device UUIDs (ADR 0011: devices are
//! the stable identities; keys are rotatable attributes), a validity window,
//! and the originating session (`on_behalf_of_session` — an attribution datum,
//! INSIDE the signed payload so the full `Requestor::FleetPeer` attribution is
//! non-forgeable end to end). It is signed by the cert's **distinct
//! capability key** ([`crate::CertPayload::capability_pubkey`], tag 9 — never
//! the root, never the transport key: ADR 0015's forbidden unification), and
//! the signature is **domain-separated from birth** (`future/0042`'s pattern;
//! the first domain-separated signature in the codebase): the signed bytes are
//! [`ENVELOPE_DOMAIN_LABEL`]` || payload_bytes`, never the bare payload.
//!
//! Verification implements clauses 1–4 of the phase-3 PRD's five-clause
//! contract, in order, fail-closed. Clause 5 (the wrapped grant decodes, is
//! not `CapabilityIssue`, and dominates the operation's required grant under
//! the canonical `Attenuable` order) is the **daemon caller's** — it owns the
//! grant vocabulary; this crate owns the cryptographic wrapper. The same
//! split applies at mint: [`mint_envelope`] validates *shape* only, and the
//! daemon-side caller refuses `CapabilityIssue` before minting (byzantion/3.2).
//!
//! **No replay nonce or ledger** (the resolved-decisions ledger, entry 3): an
//! envelope is a multi-use authorization within its validity window, not a
//! one-shot command; third-party replay is structurally dead because
//! presentation happens over mutually-authenticated QUIC where the presenter
//! IS the audience the envelope names. **Revocation = membership epoch**:
//! every verification resolves against the verifier's CURRENT installed
//! [`AuthorizedSet`], so a revoked issuer's envelopes die with the epoch that
//! removed it — zero new revocation machinery.

use ed25519_dalek::Signer;
use prost::Message;

use crate::AuthorizedSet;

/// The envelope-format version this crate mints and validates. Trust-affecting
/// evolution is a new version (with a new domain label) — unknown versions are
/// rejected, never silently ignored (the [`crate::FORMAT_VERSION`] discipline).
pub const ENVELOPE_FORMAT_VERSION: u32 = 1;

/// The domain-separation label for envelope-format v1: the signed bytes are
/// **`ENVELOPE_DOMAIN_LABEL || payload_bytes`**, never the bare payload
/// encoding (`future/0042`'s per-type, per-version pattern — a capability
/// envelope signature can never be confused with any other artifact signed by
/// the same key). The constant is public so external signers/verifiers build
/// the exact message; it is **append-only-versioned**: a new
/// `format_version` gets a NEW label constant (`…-v2\0`), never an edit here.
pub const ENVELOPE_DOMAIN_LABEL: &[u8] = b"proxenos-capability-envelope-v1\0";

/// The hard maximum validity window (7 days), enforced at mint AND re-enforced
/// at verify (`validity_window_exceeds_max`) — an issuer cannot grant longer
/// than the verifier accepts.
pub const ENVELOPE_MAX_VALIDITY_SECS: u64 = 7 * 24 * 3600;

/// The default envelope TTL (24 hours) — what the daemon-internal mint uses
/// when the caller names no window (byzantion/3.2's outbound arm). Recorded
/// re-pin trigger: byzantion/phase-4 re-pins this against measured session
/// lengths (`future/0033`'s longer-lived-with-renewal lean).
pub const ENVELOPE_DEFAULT_TTL_SECS: u64 = 24 * 3600;

/// Forward clock-skew tolerance on `issued_at` (120 s): an envelope minted by
/// a peer whose clock runs slightly ahead still verifies
/// (`issued_at ≤ now + skew`); anything further ahead is `not_yet_valid`.
pub const ENVELOPE_FORWARD_SKEW_SECS: u64 = 120;

/// The per-op envelope TTL for the fleet-view pull (`query_pools`,
/// byzantion/4.2) — the first entry of the phase-4 per-op TTL table (the
/// promised `future/0033` re-pin; mint-per-call dissolved the renewal dial).
/// The wrapped grant is write-capable (`PoolManage`) and the mint is
/// daemon-internal on a timer, so the window stays ~2× the default pull
/// cadence: a standing 24 h bearer window minted every 30 s would be a
/// standing over-delegation (envelopes are presenter-independent among
/// members within their windows — the m34-proven property).
pub const FLEET_VIEW_ENVELOPE_TTL_SECS: u64 = 120;

/// The per-op envelope TTL for the mesh inference dial (byzantion/4.3) —
/// the second entry of the phase-4 per-op TTL table (ledger entry 8).
/// Minted daemon-internal per call and verified ONCE at stream start; a
/// generation outliving the envelope is fine — mid-stream revocation is
/// the epoch sweep's job (via the registered `ConnKind::Inference`
/// connection), never the envelope's. 300 s comfortably covers dial +
/// admission + the serving seat's gate under clock skew without becoming
/// a standing bearer window.
pub const INFERENCE_ENVELOPE_TTL_SECS: u64 = 300;

/// The signed body of a capability envelope. Canonical bytes =
/// `encode_to_vec()` (the [`crate::CertPayload`] discipline). Field tags are
/// **append-only from birth**; the format is frozen from its first commit
/// (golden-vectored in `tests/vectors/`).
#[derive(Clone, PartialEq, Message)]
pub struct CapabilityEnvelopePayload {
    /// See [`ENVELOPE_FORMAT_VERSION`]. Stamped by [`mint_envelope`].
    #[prost(uint32, tag = "1")]
    pub format_version: u32,
    /// The wrapped grant as **opaque bytes** (the capabilities crate's stable
    /// protobuf wire form, `codec::encode_grant`) — this crate never decodes
    /// it; sufficiency and grant-kind checks are the daemon's (clause 5).
    #[prost(bytes = "vec", tag = "2")]
    pub grant_payload: Vec<u8>,
    /// The issuing device ([`crate::CertPayload::device_uuid`]) — resolved at
    /// verify against the installed set, never a directory.
    #[prost(string, tag = "3")]
    pub issuer_device_uuid: String,
    /// The ONE device this envelope is addressed to. Verification fails
    /// unless the presenting peer's TLS-verified `EndpointId` is this
    /// device's (clause 4) — a leaked envelope is useless to anyone else.
    #[prost(string, tag = "4")]
    pub audience_device_uuid: String,
    /// Validity lower bound (unix seconds; [`ENVELOPE_FORWARD_SKEW_SECS`]
    /// forward tolerance).
    #[prost(uint64, tag = "5")]
    pub issued_at_unix: u64,
    /// Validity upper bound (unix seconds, **exclusive**: valid while
    /// `now < expires_at_unix`).
    #[prost(uint64, tag = "6")]
    pub expires_at_unix: u64,
    /// The originating session on the ISSUER seat (a foreign UUID everywhere
    /// else — an attribution datum, never resolved locally). Inside the
    /// signed payload by design: FleetPeer attribution is non-forgeable.
    #[prost(string, tag = "7")]
    pub on_behalf_of_session: String,
}

/// A capability envelope = the canonical payload bytes + the Ed25519
/// capability-key signature over [`ENVELOPE_DOMAIN_LABEL`]` || payload`
/// (the byte-identical `{payload, sig}` container idiom of
/// [`crate::DeviceCert`] — but domain-separated).
#[derive(Clone, PartialEq, Message)]
pub struct CapabilityEnvelope {
    /// Canonical [`CapabilityEnvelopePayload`] bytes (the payload half of the
    /// signed message; the signature covers the domain label too).
    #[prost(bytes = "vec", tag = "1")]
    pub payload: Vec<u8>,
    /// Ed25519 signature by the issuer's capability key over
    /// `ENVELOPE_DOMAIN_LABEL || payload`.
    #[prost(bytes = "vec", tag = "2")]
    pub sig: Vec<u8>,
}

/// A device's capability signing key (Ed25519) — the private half of the
/// cert's tag-9 [`crate::CertPayload::capability_pubkey`] slot. Deliberately
/// opaque: no `Display`, no secret accessor, and `Debug` redacts to the
/// public half (the `Secret` discipline; the on-disk custody idiom lives in
/// `proxenos-mesh`'s keyfile module).
pub struct CapabilityKey {
    signing: ed25519_dalek::SigningKey,
}

impl std::fmt::Debug for CapabilityKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let pk = self.public_bytes();
        write!(
            f,
            "CapabilityKey(pub={})",
            pk.iter().fold(String::with_capacity(64), |mut s, b| {
                use std::fmt::Write as _;
                let _ = write!(s, "{b:02x}");
                s
            })
        )
    }
}

impl CapabilityKey {
    /// Generate a fresh capability key (the provisioner path; a daemon never
    /// self-generates — an unattested key no cert carries can sign nothing
    /// anyone accepts).
    pub fn generate() -> Self {
        let mut seed = zeroize::Zeroizing::new([0u8; 32]);
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, seed.as_mut());
        Self::from_seed(&seed)
    }

    /// Rebuild from the 32-byte seed (the keyfile/provisioner artifact form).
    /// The caller owns seed hygiene (`Zeroizing`); the key material inside
    /// zeroizes on drop (`ed25519-dalek`'s `zeroize` feature).
    pub fn from_seed(seed: &[u8; 32]) -> Self {
        Self {
            signing: ed25519_dalek::SigningKey::from_bytes(seed),
        }
    }

    /// The 32-byte public half — what a ceremony request carries into the
    /// cert's tag-9 slot, and the only half that may be logged or persisted
    /// outside the keyfile.
    pub fn public_bytes(&self) -> [u8; 32] {
        self.signing.verifying_key().to_bytes()
    }
}

/// Why an envelope failed mint-time validation or verification. Variants map
/// **1:1 onto the append-only reason strings** ([`EnvelopeError::reason`]) —
/// the `mesh.envelope_denied` payload vocabulary from birth (byzantion/3.2
/// consumes them; the `NETWORK_DENIAL_REASONS` parity rule).
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum EnvelopeError {
    /// The payload's `format_version` is not one this validator implements —
    /// reject-unknown, never silent-ignore.
    #[error("unsupported envelope format_version")]
    UnsupportedVersion,
    /// The payload bytes do not decode, or the payload shape is invalid: an
    /// empty grant/issuer/audience/session field, or a validity window that
    /// is empty or inverted (`expires_at ≤ issued_at` — checked without
    /// wrap). A well-behaved mint never emits any of these.
    #[error("malformed envelope payload")]
    Malformed,
    /// The issuer device UUID does not resolve to a cert in the verifier's
    /// INSTALLED set — covers never-members AND revoked members (clause (v)
    /// of the contract rides the same lookup: revocation = membership epoch).
    #[error("envelope issuer is not in the installed authorized set")]
    UnknownIssuer,
    /// The issuer's cert carries an empty tag-9 capability slot — every
    /// fielded cert until the epoch-4 re-key (the honest-by-construction
    /// sequencing of the byzantion/3 riders).
    #[error("envelope issuer's cert has no capability key")]
    IssuerHasNoCapabilityKey,
    /// The signature does not verify over `ENVELOPE_DOMAIN_LABEL || payload`
    /// under the issuer cert's capability key. Also covers a capability slot
    /// whose bytes are not a valid Ed25519 public key (wrong length or a
    /// non-decodable point): no signature can verify under an unparseable
    /// key, and a distinct reason would leak nothing actionable beyond
    /// "re-key the issuer".
    #[error("bad envelope signature")]
    BadSignature,
    /// The audience device UUID is not the PRESENTING peer's device: the
    /// audience doesn't resolve in the installed set, or its cert binds a
    /// different `EndpointId` than the TLS-verified presenter.
    #[error("envelope audience is not the presenting peer")]
    AudienceMismatch,
    /// `issued_at` is more than [`ENVELOPE_FORWARD_SKEW_SECS`] in the future.
    #[error("envelope not yet valid")]
    NotYetValid,
    /// `now` has reached `expires_at` (the bound is exclusive).
    #[error("envelope expired")]
    Expired,
    /// The validity window exceeds [`ENVELOPE_MAX_VALIDITY_SECS`] — refused
    /// at mint and re-enforced at verify.
    #[error("envelope validity window exceeds the hard maximum")]
    ValidityWindowExceedsMax,
}

impl EnvelopeError {
    /// The append-only reason string — the `mesh.envelope_denied` payload
    /// vocabulary (byzantion/3.2). Strings are frozen from birth; a new
    /// failure mode is a NEW variant + string, never a rename.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::UnsupportedVersion => "unsupported_version",
            Self::Malformed => "malformed",
            Self::UnknownIssuer => "unknown_issuer",
            Self::IssuerHasNoCapabilityKey => "issuer_has_no_capability_key",
            Self::BadSignature => "bad_signature",
            Self::AudienceMismatch => "audience_mismatch",
            Self::NotYetValid => "not_yet_valid",
            Self::Expired => "expired",
            Self::ValidityWindowExceedsMax => "validity_window_exceeds_max",
        }
    }
}

/// Shape-check a payload's non-signature invariants — shared by mint (refuse
/// at the source) and verify (a well-behaved mint never emits these, but a
/// validator still refuses them; the [`crate::verify_cert`] discipline).
fn check_shape(payload: &CapabilityEnvelopePayload) -> Result<(), EnvelopeError> {
    if payload.grant_payload.is_empty()
        || payload.issuer_device_uuid.is_empty()
        || payload.audience_device_uuid.is_empty()
        || payload.on_behalf_of_session.is_empty()
    {
        return Err(EnvelopeError::Malformed);
    }
    let window = payload
        .expires_at_unix
        .checked_sub(payload.issued_at_unix)
        .ok_or(EnvelopeError::Malformed)?;
    if window == 0 {
        return Err(EnvelopeError::Malformed);
    }
    if window > ENVELOPE_MAX_VALIDITY_SECS {
        return Err(EnvelopeError::ValidityWindowExceedsMax);
    }
    Ok(())
}

/// The exact signed message: [`ENVELOPE_DOMAIN_LABEL`]` || payload_bytes`.
fn domain_separated(payload_bytes: &[u8]) -> Vec<u8> {
    let mut msg = Vec::with_capacity(ENVELOPE_DOMAIN_LABEL.len() + payload_bytes.len());
    msg.extend_from_slice(ENVELOPE_DOMAIN_LABEL);
    msg.extend_from_slice(payload_bytes);
    msg
}

/// Mint a capability envelope over `payload`, signed by `key` (the issuer's
/// capability key). Stamps [`ENVELOPE_FORMAT_VERSION`] — the mint, not the
/// caller, owns the version — and refuses malformed shapes at the source:
/// empty grant/issuer/audience/session fields, an empty or inverted validity
/// window, and windows over [`ENVELOPE_MAX_VALIDITY_SECS`].
///
/// **Which side carries which check** (the PRD's recorded split): this mint
/// validates *shape only* — `grant_payload` stays opaque here, so the
/// grant-kind refusal (envelopes never wrap `CapabilityIssue`) is the
/// **daemon-side caller's** pre-check before minting, and the sufficiency
/// check (clause 5) is the serving daemon's after [`verify_envelope`]. This
/// crate deliberately cannot perform either: it has no dependency on the
/// capabilities crate and never decodes grants.
///
/// Timestamps are the caller's (`issued_at_unix` = the caller's now;
/// [`ENVELOPE_DEFAULT_TTL_SECS`] is the recorded default window) — this crate
/// stays clock-free, which is also what makes the golden vectors byte-stable.
pub fn mint_envelope(
    key: &CapabilityKey,
    mut payload: CapabilityEnvelopePayload,
) -> Result<CapabilityEnvelope, EnvelopeError> {
    payload.format_version = ENVELOPE_FORMAT_VERSION;
    check_shape(&payload)?;
    let bytes = payload.encode_to_vec();
    let sig = key.signing.sign(&domain_separated(&bytes));
    Ok(CapabilityEnvelope {
        payload: bytes,
        sig: sig.to_bytes().to_vec(),
    })
}

/// The result of a successful [`verify_envelope`]: the verified payload,
/// exposed read-only. **No public constructor** — only verification builds
/// one (the `CapabilityCheckPass` discipline), so holding a
/// `VerifiedEnvelope` IS the evidence that clauses 1–4 passed against the
/// installed set the caller supplied.
///
/// Contents are public material (opaque grant bytes, device/session UUIDs,
/// timestamps) — `Debug` is derived deliberately.
#[derive(Debug)]
pub struct VerifiedEnvelope {
    payload: CapabilityEnvelopePayload,
}

impl VerifiedEnvelope {
    /// The wrapped grant's opaque bytes — the daemon decodes these and
    /// performs clause 5 (grant-kind refusal + `Attenuable` sufficiency).
    pub fn grant_payload(&self) -> &[u8] {
        &self.payload.grant_payload
    }

    /// The verified issuer device UUID — the `Requestor::FleetPeer` node
    /// identity on the serving seat's audit records.
    pub fn issuer_device_uuid(&self) -> &str {
        &self.payload.issuer_device_uuid
    }

    /// The originating session on the issuer seat (a foreign UUID here — an
    /// attribution datum, never resolved locally).
    pub fn on_behalf_of_session(&self) -> &str {
        &self.payload.on_behalf_of_session
    }
}

/// Verify a capability envelope received by THIS seat, against its INSTALLED
/// `set` at `now_unix` — clauses 1–4 of the phase-3 contract, in order,
/// fail-closed.
///
/// `local_endpoint_id` is the VERIFIER's own TLS-bound `EndpointId` — pass
/// your own, never the peer's. Clause 4 resolves the AUDIENCE device named in
/// the payload and requires its cert to bind that id, so the envelope must
/// have been minted FOR this seat. Passing the presenting peer's id instead
/// would collapse audience-binding into "the audience is whoever presents
/// it": a self-addressed envelope, or one addressed to seat B, would then be
/// accepted at any seat the named audience dials — cross-seat replay. Both
/// production call sites (`daemon/src/stoa.rs`, `daemon/src/inference.rs`)
/// pass `self.local_endpoint_id`, and the mint side sets
/// `audience_device_uuid` to the seat being DIALED, so this is the contract
/// the code has always implemented; only the parameter name and this
/// paragraph were inverted.
///
/// The clauses:
///
/// 1. the payload decodes ([`EnvelopeError::Malformed`]) and its
///    `format_version` is known ([`EnvelopeError::UnsupportedVersion`]);
/// 2. the issuer device resolves in `set`, and its cert has not lapsed at
///    `now_unix` ([`EnvelopeError::UnknownIssuer`]), with a non-empty
///    capability slot ([`EnvelopeError::IssuerHasNoCapabilityKey`]);
/// 3. the Ed25519 signature verifies over
///    [`ENVELOPE_DOMAIN_LABEL`]` || payload` under that capability key
///    ([`EnvelopeError::BadSignature`]);
/// 4. the audience device resolves in `set`, its cert binds
///    `local_endpoint_id` and has not lapsed at `now_unix`
///    ([`EnvelopeError::AudienceMismatch`]) — the
///    clause-4 resolution runs HERE, on the TLS ground truth, so a caller
///    cannot miscarry it; and `now` sits inside the validity window
///    ([`EnvelopeError::NotYetValid`] / [`EnvelopeError::Expired`] /
///    [`EnvelopeError::ValidityWindowExceedsMax`]).
///
/// Clause 5 (the wrapped grant decodes, is not `CapabilityIssue`, and
/// dominates the required grant) is the daemon's, on
/// [`VerifiedEnvelope::grant_payload`] — this crate never decodes grants.
///
/// Clause 3 verifies over the RECEIVED payload bytes exactly as carried —
/// never a re-encoding — so a signature-covered unknown payload field
/// verifies and is semantically inert.
///
/// Passing the CURRENT installed set is what makes revocation = membership
/// epoch true: authority is never cached across requests; a revoked issuer
/// fails clause 2 the moment the new epoch installs.
///
/// Clauses 2 and 4 are judged at `now_unix` too (`future/0120`), each
/// lapsed cert treated as if it had never entered the set: an issuer whose
/// cert lapsed since the set was built is refused `unknown_issuer`, so a
/// lapsed member's capability key mints nothing that verifies, however fresh
/// the envelope; and a verifier whose OWN cert has lapsed refuses every
/// envelope `audience_mismatch`, so a seat that is no longer a member serves
/// nothing even to a peer that skipped its own handshake check. The instant
/// is inclusive, as [`AuthorizedSet::contains_at`] and [`crate::verify_cert`]
/// read it.
pub fn verify_envelope(
    envelope: &CapabilityEnvelope,
    local_endpoint_id: &[u8; 32],
    set: &AuthorizedSet,
    now_unix: u64,
) -> Result<VerifiedEnvelope, EnvelopeError> {
    // Clause 1: decode + version.
    let payload = CapabilityEnvelopePayload::decode(envelope.payload.as_slice())
        .map_err(|_| EnvelopeError::Malformed)?;
    if payload.format_version != ENVELOPE_FORMAT_VERSION {
        return Err(EnvelopeError::UnsupportedVersion);
    }

    // Clause 2: issuer resolution against the INSTALLED set, at the clock.
    let issuer = set
        .member(&payload.issuer_device_uuid)
        .filter(|m| now_unix <= m.not_after_unix)
        .ok_or(EnvelopeError::UnknownIssuer)?;
    if issuer.capability_pubkey.is_empty() {
        return Err(EnvelopeError::IssuerHasNoCapabilityKey);
    }

    // Clause 3: the domain-separated signature under the issuer's capability
    // key. An unparseable slot (wrong length / invalid point) is BadSignature
    // — see the variant docs.
    //
    // `verify_strict`, NOT `verify`: the permissive check accepts the
    // cofactorless equation [S]B = R + [k]A, which for a low-order A is
    // satisfied by S = 0, R = A over ANY message — a forgery needing no
    // private key. `crate::is_valid_capability_pubkey` keeps such a slot out
    // of the set at cert mint and verify; this is the second line, so a key
    // reaching here from a pre-hardening path still cannot be forged under.
    let pk_bytes: [u8; 32] = issuer
        .capability_pubkey
        .as_slice()
        .try_into()
        .map_err(|_| EnvelopeError::BadSignature)?;
    let vk = ed25519_dalek::VerifyingKey::from_bytes(&pk_bytes)
        .map_err(|_| EnvelopeError::BadSignature)?;
    let sig = ed25519_dalek::Signature::from_slice(&envelope.sig)
        .map_err(|_| EnvelopeError::BadSignature)?;
    vk.verify_strict(&domain_separated(&envelope.payload), &sig)
        .map_err(|_| EnvelopeError::BadSignature)?;

    // Clause 4: the audience named in the payload IS this verifier (resolved
    // via the set's cert-bound EndpointId), then the validity window. The
    // comparison is against OUR endpoint id, not the presenter's — see the
    // fn doc for why the inverse is a cross-seat replay.
    let audience = set
        .member(&payload.audience_device_uuid)
        .filter(|m| now_unix <= m.not_after_unix)
        .ok_or(EnvelopeError::AudienceMismatch)?;
    if &audience.endpoint_id != local_endpoint_id {
        return Err(EnvelopeError::AudienceMismatch);
    }
    if payload.issued_at_unix > now_unix.saturating_add(ENVELOPE_FORWARD_SKEW_SECS) {
        return Err(EnvelopeError::NotYetValid);
    }
    if now_unix >= payload.expires_at_unix {
        return Err(EnvelopeError::Expired);
    }
    check_shape(&payload)?;

    Ok(VerifiedEnvelope { payload })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CertPayload, MeshRoot, VerifierPolicy};
    // The permissive verifier, for the arms that assert what it would have
    // accepted — production clause 3 uses `verify_strict`.
    use ed25519_dalek::Verifier;
    use std::collections::HashMap;

    const NOW: u64 = 1_800_000_000;

    /// Sign an arbitrary envelope payload WITHOUT the mint-time stamping and
    /// shape validation — for exercising verify-side rejection of payloads a
    /// well-behaved mint never emits (the `sign_raw_for_tests` pattern).
    fn sign_raw_envelope(
        key: &CapabilityKey,
        payload: &CapabilityEnvelopePayload,
    ) -> CapabilityEnvelope {
        let bytes = payload.encode_to_vec();
        let sig = key.signing.sign(&domain_separated(&bytes));
        CapabilityEnvelope {
            payload: bytes,
            sig: sig.to_bytes().to_vec(),
        }
    }

    /// A two-member world: issuer "dev-a" (endpoint [1;32]) with a real
    /// capability key, audience "dev-b" (endpoint [2;32]) with its own.
    struct World {
        set: AuthorizedSet,
        issuer_key: CapabilityKey,
        issuer_endpoint: [u8; 32],
        audience_endpoint: [u8; 32],
    }

    fn member_payload(id: [u8; 32], device: &str, capability_pubkey: Vec<u8>) -> CertPayload {
        CertPayload {
            endpoint_id: id.to_vec(),
            device_uuid: device.to_string(),
            user_id: "user".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix: NOW + 3600,
            format_version: 0,
            capability_pubkey,
            transport_key_kind: 0,
            not_before_unix: 0,
            key_provenance: 0,
            issuer_key_sec1: vec![],
        }
    }

    fn world() -> World {
        world_with_issuer_capability(None)
    }

    /// `world()`, with the issuer's and the audience's certs lapsing at the
    /// given instants, so each clock clause can be judged on its own.
    fn world_lapsing(issuer_not_after: u64, audience_not_after: u64) -> World {
        let root = MeshRoot::generate();
        let issuer_key = CapabilityKey::generate();
        let audience_key = CapabilityKey::generate();
        let (issuer_endpoint, audience_endpoint) = ([1u8; 32], [2u8; 32]);
        let cert = |id: [u8; 32], device: &str, slot: Vec<u8>, not_after: u64| {
            let mut p = member_payload(id, device, slot);
            p.not_after_unix = not_after;
            root.mint(p).unwrap()
        };
        let certs = vec![
            cert(
                issuer_endpoint,
                "00000000-0000-4000-8000-0000000000da",
                issuer_key.public_bytes().to_vec(),
                issuer_not_after,
            ),
            cert(
                audience_endpoint,
                "00000000-0000-4000-8000-0000000000db",
                audience_key.public_bytes().to_vec(),
                audience_not_after,
            ),
        ];
        let set = AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &certs, &[]).expect("sign snapshot"),
            &root.root_public_sec1(),
            NOW,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        World {
            set,
            issuer_key,
            issuer_endpoint,
            audience_endpoint,
        }
    }

    /// Build the world, overriding the issuer cert's capability slot when
    /// `issuer_capability` is `Some` (empty / garbage-slot cases).
    fn world_with_issuer_capability(issuer_capability: Option<Vec<u8>>) -> World {
        let root = MeshRoot::generate();
        let issuer_key = CapabilityKey::generate();
        let audience_key = CapabilityKey::generate();
        let issuer_endpoint = [1u8; 32];
        let audience_endpoint = [2u8; 32];
        let slot = issuer_capability.unwrap_or_else(|| issuer_key.public_bytes().to_vec());
        let certs = vec![
            root.mint(member_payload(
                issuer_endpoint,
                "00000000-0000-4000-8000-0000000000da",
                slot,
            ))
            .unwrap(),
            root.mint(member_payload(
                audience_endpoint,
                "00000000-0000-4000-8000-0000000000db",
                audience_key.public_bytes().to_vec(),
            ))
            .unwrap(),
        ];
        let snapshot = root.sign_snapshot(1, &certs, &[]).expect("sign snapshot");
        let set = AuthorizedSet::from_snapshot(
            &snapshot,
            &root.root_public_sec1(),
            NOW,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        World {
            set,
            issuer_key,
            issuer_endpoint,
            audience_endpoint,
        }
    }

    /// A world whose issuer slot bypasses the cert plane entirely: the set is
    /// built by hand because [`crate::verify_cert`] now refuses every slot
    /// these arms need to place, so no snapshot can carry one. That refusal IS
    /// the first line ([`crate::tests::weak_capability_pubkey_never_reaches_a_set`]);
    /// these arms exercise the second — clause 3's `verify_strict` holding on a
    /// key that reached the verifier anyway.
    ///
    /// The set is an EXHAUSTIVE struct literal on purpose: a new
    /// [`AuthorizedSet`] field breaks this build, which is the prompt to decide
    /// what the field should be for a hand-built set. Do NOT "fix" that with
    /// `..Default::default()` — `AuthorizedSet` derives `Default`, so the
    /// spread would absorb every future field silently and this helper would
    /// stop tracking the type.
    fn world_with_raw_issuer_slot(slot: Vec<u8>) -> World {
        let issuer_endpoint = [1u8; 32];
        let audience_endpoint = [2u8; 32];
        World {
            set: AuthorizedSet {
                ids: HashMap::from([
                    (issuer_endpoint, NOW + 3600),
                    (audience_endpoint, NOW + 3600),
                ]),
                members: HashMap::from([
                    (
                        "00000000-0000-4000-8000-0000000000da".to_string(),
                        crate::MemberRecord {
                            endpoint_id: issuer_endpoint,
                            capability_pubkey: slot,
                            not_after_unix: NOW + 3600,
                        },
                    ),
                    (
                        "00000000-0000-4000-8000-0000000000db".to_string(),
                        crate::MemberRecord {
                            endpoint_id: audience_endpoint,
                            capability_pubkey: vec![],
                            not_after_unix: NOW + 3600,
                        },
                    ),
                ]),
                epoch: 1,
                relay_entries: vec![],
                ceiling_dropped_not_after: vec![],
                hashes: None,
            },
            issuer_key: CapabilityKey::generate(),
            issuer_endpoint,
            audience_endpoint,
        }
    }

    fn valid_payload() -> CapabilityEnvelopePayload {
        CapabilityEnvelopePayload {
            format_version: 0, // stamped by mint
            grant_payload: b"opaque-grant-bytes".to_vec(),
            issuer_device_uuid: "00000000-0000-4000-8000-0000000000da".to_string(),
            audience_device_uuid: "00000000-0000-4000-8000-0000000000db".to_string(),
            issued_at_unix: NOW - 60,
            expires_at_unix: NOW - 60 + ENVELOPE_DEFAULT_TTL_SECS,
            on_behalf_of_session: "11111111-2222-3333-4444-555555555555".to_string(),
        }
    }

    #[test]
    fn mint_verify_round_trip_exposes_the_verified_fields() {
        let w = world();
        let envelope = mint_envelope(&w.issuer_key, valid_payload()).unwrap();
        let verified = verify_envelope(&envelope, &w.audience_endpoint, &w.set, NOW).unwrap();
        assert_eq!(verified.grant_payload(), b"opaque-grant-bytes");
        assert_eq!(
            verified.issuer_device_uuid(),
            "00000000-0000-4000-8000-0000000000da"
        );
        assert_eq!(
            verified.on_behalf_of_session(),
            "11111111-2222-3333-4444-555555555555"
        );
    }

    #[test]
    fn a_resigned_unknown_envelope_payload_field_verifies_with_known_field_semantics() {
        // The grant plane's payload compatibility rule at the envelope: an
        // unknown payload field the issuer's CAPABILITY key signed verifies,
        // with semantics equal to the known-field decode. The envelope format
        // is frozen, so nothing emits such bytes today — this pins the
        // verifier against the two canonicalizing refactor shapes
        // (re-encode-then-verify, strict non-canonical refusal), either of
        // which would land green on every round-trip test because mint output
        // is canonical by construction.
        let w = world();
        let envelope = mint_envelope(&w.issuer_key, valid_payload()).unwrap();

        // Field 1000, wire type 2: key = (1000 << 3) | 2 = 8002 = varint
        // [0xC2, 0x3E], then a 3-byte body — far above every real payload tag.
        let mut appended = envelope.payload.clone();
        appended.extend_from_slice(&[0xC2, 0x3E, 0x03, 0xAA, 0xBB, 0xCC]);
        let sig = w.issuer_key.signing.sign(&domain_separated(&appended));
        let resigned = CapabilityEnvelope {
            payload: appended,
            sig: sig.to_bytes().to_vec(),
        };

        let verified = verify_envelope(&resigned, &w.audience_endpoint, &w.set, NOW)
            .expect("a signature-covered unknown payload field must verify");
        assert_eq!(verified.grant_payload(), b"opaque-grant-bytes");
        // "Semantically inert" made exact: the decode equals the known-field
        // decode, field for field.
        assert_eq!(
            CapabilityEnvelopePayload::decode(resigned.payload.as_slice()).expect("decode"),
            CapabilityEnvelopePayload::decode(envelope.payload.as_slice()).expect("decode"),
        );
    }

    #[test]
    fn signature_is_domain_separated_not_bare() {
        // The signature covers ENVELOPE_DOMAIN_LABEL || payload: it verifies
        // under dalek over that exact message, and a signature over the BARE
        // payload bytes must be refused — the separation is applied, not
        // aspirational.
        let w = world();
        let envelope = mint_envelope(&w.issuer_key, valid_payload()).unwrap();

        let vk = ed25519_dalek::VerifyingKey::from_bytes(&w.issuer_key.public_bytes()).unwrap();
        let sig = ed25519_dalek::Signature::from_slice(&envelope.sig).unwrap();
        vk.verify(&domain_separated(&envelope.payload), &sig)
            .expect("signature must cover label || payload");
        assert!(vk.verify(&envelope.payload, &sig).is_err());

        let bare_sig = w.issuer_key.signing.sign(&envelope.payload);
        let bare = CapabilityEnvelope {
            payload: envelope.payload.clone(),
            sig: bare_sig.to_bytes().to_vec(),
        };
        assert_eq!(
            verify_envelope(&bare, &w.audience_endpoint, &w.set, NOW).unwrap_err(),
            EnvelopeError::BadSignature
        );
    }

    #[test]
    fn mint_stamps_the_format_version() {
        let w = world();
        let mut p = valid_payload();
        p.format_version = 999; // the mint, not the caller, owns the version
        let envelope = mint_envelope(&w.issuer_key, p).unwrap();
        let decoded = CapabilityEnvelopePayload::decode(envelope.payload.as_slice()).unwrap();
        assert_eq!(decoded.format_version, ENVELOPE_FORMAT_VERSION);
    }

    #[test]
    fn mint_refuses_malformed_shapes_at_the_source() {
        let w = world();
        type Mutation = fn(&mut CapabilityEnvelopePayload);
        let cases: &[(&str, Mutation, EnvelopeError)] = &[
            (
                "empty grant",
                |p| p.grant_payload.clear(),
                EnvelopeError::Malformed,
            ),
            (
                "empty issuer",
                |p| p.issuer_device_uuid.clear(),
                EnvelopeError::Malformed,
            ),
            (
                "empty audience",
                |p| p.audience_device_uuid.clear(),
                EnvelopeError::Malformed,
            ),
            (
                "empty session",
                |p| p.on_behalf_of_session.clear(),
                EnvelopeError::Malformed,
            ),
            (
                "zero window",
                |p| p.expires_at_unix = p.issued_at_unix,
                EnvelopeError::Malformed,
            ),
            (
                "inverted window",
                |p| p.expires_at_unix = p.issued_at_unix - 1,
                EnvelopeError::Malformed,
            ),
            (
                "over-max window",
                |p| p.expires_at_unix = p.issued_at_unix + ENVELOPE_MAX_VALIDITY_SECS + 1,
                EnvelopeError::ValidityWindowExceedsMax,
            ),
        ];
        for (name, mutate, expected) in cases {
            let mut p = valid_payload();
            mutate(&mut p);
            assert_eq!(
                mint_envelope(&w.issuer_key, p).unwrap_err(),
                *expected,
                "mint case {name:?}"
            );
        }
        // The max window itself is allowed (the bound is inclusive).
        let mut at_max = valid_payload();
        at_max.expires_at_unix = at_max.issued_at_unix + ENVELOPE_MAX_VALIDITY_SECS;
        assert!(mint_envelope(&w.issuer_key, at_max).is_ok());
    }

    #[test]
    fn tampered_payload_and_sig_fail_bad_signature() {
        let w = world();
        let envelope = mint_envelope(&w.issuer_key, valid_payload()).unwrap();

        // Flip a byte inside the grant VALUE (tag 1 format_version encodes as
        // [0x08, 0x01], tag 2 grant as [0x12, len, <bytes>] — index 4 is a
        // grant byte): the payload stays decodable and the issuer/audience
        // fields are untouched, so the failure is exactly the signature check.
        let mut payload_tamper = envelope.clone();
        payload_tamper.payload[4] ^= 0x01;
        assert_eq!(
            verify_envelope(&payload_tamper, &w.audience_endpoint, &w.set, NOW).unwrap_err(),
            EnvelopeError::BadSignature
        );

        let mut sig_tamper = envelope.clone();
        sig_tamper.sig[0] ^= 0xff;
        assert_eq!(
            verify_envelope(&sig_tamper, &w.audience_endpoint, &w.set, NOW).unwrap_err(),
            EnvelopeError::BadSignature
        );

        let mut sig_truncated = envelope;
        sig_truncated.sig.truncate(63);
        assert_eq!(
            verify_envelope(&sig_truncated, &w.audience_endpoint, &w.set, NOW).unwrap_err(),
            EnvelopeError::BadSignature
        );
    }

    #[test]
    fn wrong_signer_fails_bad_signature() {
        // Signed by a DIFFERENT capability key while claiming dev-a as
        // issuer: resolution succeeds, the signature must not.
        let w = world();
        let imposter = CapabilityKey::generate();
        let envelope = mint_envelope(&imposter, valid_payload()).unwrap();
        assert_eq!(
            verify_envelope(&envelope, &w.audience_endpoint, &w.set, NOW).unwrap_err(),
            EnvelopeError::BadSignature
        );
    }

    #[test]
    fn unknown_issuer_is_refused_before_any_signature_check() {
        let w = world();
        let mut p = valid_payload();
        p.issuer_device_uuid = "00000000-0000-4000-8000-0000000000d0".to_string();
        let envelope = mint_envelope(&w.issuer_key, p).unwrap();
        assert_eq!(
            verify_envelope(&envelope, &w.audience_endpoint, &w.set, NOW).unwrap_err(),
            EnvelopeError::UnknownIssuer
        );
    }

    /// `future/0120`: an issuer the installed set still carries is refused
    /// `unknown_issuer` once its cert has lapsed at the verifier's clock,
    /// inclusive of the instant. The audience's cert and the envelope's own
    /// window are in window throughout, so only clause 2's clock can refuse.
    #[test]
    fn a_lapsed_issuer_is_refused_unknown_issuer_at_the_verifiers_clock() {
        let w = world_lapsing(NOW + 3600, NOW + 7200);
        let envelope = mint_envelope(&w.issuer_key, valid_payload()).unwrap();
        for now in [NOW, NOW + 3600] {
            assert!(
                verify_envelope(&envelope, &w.audience_endpoint, &w.set, now).is_ok(),
                "in window at {now}"
            );
        }
        assert_eq!(
            verify_envelope(&envelope, &w.audience_endpoint, &w.set, NOW + 3601).unwrap_err(),
            EnvelopeError::UnknownIssuer,
            "lapsed one second past its cert's expiry"
        );
    }

    /// `future/0120`: a verifier whose OWN cert has lapsed at its clock
    /// refuses every envelope `audience_mismatch`, inclusive of the instant,
    /// even one from a live issuer inside its window (the peer's own
    /// handshake check is the only other thing that would stop it).
    #[test]
    fn a_verifier_whose_own_cert_lapsed_refuses_audience_mismatch_at_its_clock() {
        let w = world_lapsing(NOW + 7200, NOW + 3600);
        let envelope = mint_envelope(&w.issuer_key, valid_payload()).unwrap();
        for now in [NOW, NOW + 3600] {
            assert!(
                verify_envelope(&envelope, &w.audience_endpoint, &w.set, now).is_ok(),
                "in window at {now}"
            );
        }
        assert_eq!(
            verify_envelope(&envelope, &w.audience_endpoint, &w.set, NOW + 3601).unwrap_err(),
            EnvelopeError::AudienceMismatch,
            "this seat's own cert lapsed one second ago"
        );
    }

    #[test]
    fn empty_capability_slot_is_refused() {
        // Every fielded cert until the epoch-4 re-key: the issuer is a real
        // member whose cert carries no capability key — fail closed with the
        // named reason (the rider's honest-by-construction sequencing).
        let w = world_with_issuer_capability(Some(vec![]));
        let envelope = mint_envelope(&w.issuer_key, valid_payload()).unwrap();
        assert_eq!(
            verify_envelope(&envelope, &w.audience_endpoint, &w.set, NOW).unwrap_err(),
            EnvelopeError::IssuerHasNoCapabilityKey
        );
    }

    #[test]
    fn unparseable_capability_slot_is_bad_signature() {
        // Wrong-length slot bytes: no signature can verify under an
        // unparseable key.
        let w = world_with_raw_issuer_slot(vec![0xAB; 16]);
        let envelope = mint_envelope(&w.issuer_key, valid_payload()).unwrap();
        assert_eq!(
            verify_envelope(&envelope, &w.audience_endpoint, &w.set, NOW).unwrap_err(),
            EnvelopeError::BadSignature
        );
    }

    /// The Ed25519 identity point (0, 1) in compressed form: y = 1 little-endian
    /// with a zero x-sign bit. A canonical encoding `VerifyingKey::from_bytes`
    /// accepts, of order 1.
    const IDENTITY_POINT: [u8; 32] = {
        let mut b = [0u8; 32];
        b[0] = 1;
        b
    };

    #[test]
    fn low_order_capability_key_cannot_be_forged_under() {
        // The keyless forgery: for a low-order A the cofactorless equation
        // [S]B = R + [k]A is satisfied by S = 0, R = A over ANY message, so
        // this 64-byte constant needs no private key — there is none in this
        // test. `verify_strict` in clause 3 is what refuses it.
        //
        let mut sig = [0u8; 64];
        sig[0] = 1; // R = the identity point; S stays zero

        let mut payload = valid_payload();
        payload.format_version = ENVELOPE_FORMAT_VERSION;
        let envelope = CapabilityEnvelope {
            payload: payload.encode_to_vec(),
            sig: sig.to_vec(),
        };

        for (name, slot) in [
            ("identity", IDENTITY_POINT),
            // y = 0 decompresses to a point of order 4 — the value a zeroed
            // provisioning buffer produces.
            ("all-zeros", [0u8; 32]),
        ] {
            let w = world_with_raw_issuer_slot(slot.to_vec());
            assert_eq!(
                verify_envelope(&envelope, &w.audience_endpoint, &w.set, NOW).unwrap_err(),
                EnvelopeError::BadSignature,
                "low-order slot {name:?} must not admit the forgery"
            );
        }
    }

    #[test]
    fn audience_mismatch_arms() {
        let w = world();
        let envelope = mint_envelope(&w.issuer_key, valid_payload()).unwrap();

        // Presented by the ISSUER's endpoint (a member, but not the audience).
        assert_eq!(
            verify_envelope(&envelope, &w.issuer_endpoint, &w.set, NOW).unwrap_err(),
            EnvelopeError::AudienceMismatch
        );
        // Presented by an endpoint outside the set entirely.
        assert_eq!(
            verify_envelope(&envelope, &[9u8; 32], &w.set, NOW).unwrap_err(),
            EnvelopeError::AudienceMismatch
        );
        // Audience device not in the set.
        let mut p = valid_payload();
        p.audience_device_uuid = "00000000-0000-4000-8000-0000000000d0".to_string();
        let envelope = mint_envelope(&w.issuer_key, p).unwrap();
        assert_eq!(
            verify_envelope(&envelope, &w.audience_endpoint, &w.set, NOW).unwrap_err(),
            EnvelopeError::AudienceMismatch
        );
    }

    #[test]
    fn validity_window_boundaries() {
        let w = world();

        // issued_at exactly at the skew bound passes; one past fails.
        let mut at_skew = valid_payload();
        at_skew.issued_at_unix = NOW + ENVELOPE_FORWARD_SKEW_SECS;
        at_skew.expires_at_unix = at_skew.issued_at_unix + 3600;
        let envelope = mint_envelope(&w.issuer_key, at_skew).unwrap();
        assert!(verify_envelope(&envelope, &w.audience_endpoint, &w.set, NOW).is_ok());

        let mut past_skew = valid_payload();
        past_skew.issued_at_unix = NOW + ENVELOPE_FORWARD_SKEW_SECS + 1;
        past_skew.expires_at_unix = past_skew.issued_at_unix + 3600;
        let envelope = mint_envelope(&w.issuer_key, past_skew).unwrap();
        assert_eq!(
            verify_envelope(&envelope, &w.audience_endpoint, &w.set, NOW).unwrap_err(),
            EnvelopeError::NotYetValid
        );

        // expires_at is exclusive: now == expires_at is expired; one before is not.
        let mut expiring = valid_payload();
        expiring.issued_at_unix = NOW - 3600;
        expiring.expires_at_unix = NOW;
        let envelope = mint_envelope(&w.issuer_key, expiring).unwrap();
        assert_eq!(
            verify_envelope(&envelope, &w.audience_endpoint, &w.set, NOW).unwrap_err(),
            EnvelopeError::Expired
        );
        let mut alive = valid_payload();
        alive.issued_at_unix = NOW - 3600;
        alive.expires_at_unix = NOW + 1;
        let envelope = mint_envelope(&w.issuer_key, alive).unwrap();
        assert!(verify_envelope(&envelope, &w.audience_endpoint, &w.set, NOW).is_ok());
    }

    #[test]
    fn over_max_window_is_reenforced_at_verify() {
        // A rogue mint (raw-signed) granting past the hard max: the verifier
        // refuses it even though the signature is genuine.
        let w = world();
        let mut p = valid_payload();
        p.format_version = ENVELOPE_FORMAT_VERSION;
        p.expires_at_unix = p.issued_at_unix + ENVELOPE_MAX_VALIDITY_SECS + 1;
        let envelope = sign_raw_envelope(&w.issuer_key, &p);
        assert_eq!(
            verify_envelope(&envelope, &w.audience_endpoint, &w.set, NOW).unwrap_err(),
            EnvelopeError::ValidityWindowExceedsMax
        );
    }

    #[test]
    fn unknown_version_and_malformed_payload_are_refused() {
        let w = world();
        let mut future = valid_payload();
        future.format_version = ENVELOPE_FORMAT_VERSION + 1;
        let envelope = sign_raw_envelope(&w.issuer_key, &future);
        assert_eq!(
            verify_envelope(&envelope, &w.audience_endpoint, &w.set, NOW).unwrap_err(),
            EnvelopeError::UnsupportedVersion
        );

        let garbage = CapabilityEnvelope {
            payload: vec![0xff, 0xff, 0xff],
            sig: vec![0u8; 64],
        };
        assert_eq!(
            verify_envelope(&garbage, &w.audience_endpoint, &w.set, NOW).unwrap_err(),
            EnvelopeError::Malformed
        );
    }

    #[test]
    fn revoked_issuer_fails_unknown_issuer_under_the_new_epoch() {
        // Revocation = membership epoch (ledger entry 3): the same envelope
        // verifies under epoch 1 and dies under epoch 2's set — clause (v)
        // rides the clause-2 lookup, zero extra machinery.
        let root = MeshRoot::generate();
        let issuer_key = CapabilityKey::generate();
        let certs = vec![
            root.mint(member_payload(
                [1u8; 32],
                "00000000-0000-4000-8000-0000000000da",
                issuer_key.public_bytes().to_vec(),
            ))
            .unwrap(),
            root.mint(member_payload(
                [2u8; 32],
                "00000000-0000-4000-8000-0000000000db",
                vec![],
            ))
            .unwrap(),
        ];
        let epoch1 = AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &certs, &[]).expect("sign snapshot"),
            &root.root_public_sec1(),
            NOW,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        let epoch2 = AuthorizedSet::from_snapshot(
            &root
                .sign_snapshot(2, &certs, &["00000000-0000-4000-8000-0000000000da"])
                .expect("sign snapshot"),
            &root.root_public_sec1(),
            NOW,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();

        let envelope = mint_envelope(&issuer_key, valid_payload()).unwrap();
        assert!(verify_envelope(&envelope, &[2u8; 32], &epoch1, NOW).is_ok());
        assert_eq!(
            verify_envelope(&envelope, &[2u8; 32], &epoch2, NOW).unwrap_err(),
            EnvelopeError::UnknownIssuer
        );
    }

    #[test]
    fn reason_strings_are_the_frozen_vocabulary() {
        // The mesh.envelope_denied payload vocabulary (byzantion/3.2) —
        // append-only from birth; this pin makes a rename a test failure.
        let table: &[(EnvelopeError, &str)] = &[
            (EnvelopeError::UnsupportedVersion, "unsupported_version"),
            (EnvelopeError::Malformed, "malformed"),
            (EnvelopeError::UnknownIssuer, "unknown_issuer"),
            (
                EnvelopeError::IssuerHasNoCapabilityKey,
                "issuer_has_no_capability_key",
            ),
            (EnvelopeError::BadSignature, "bad_signature"),
            (EnvelopeError::AudienceMismatch, "audience_mismatch"),
            (EnvelopeError::NotYetValid, "not_yet_valid"),
            (EnvelopeError::Expired, "expired"),
            (
                EnvelopeError::ValidityWindowExceedsMax,
                "validity_window_exceeds_max",
            ),
        ];
        for (err, expected) in table {
            assert_eq!(err.reason(), *expected);
        }
    }

    #[test]
    fn capability_key_debug_redacts_to_the_public_half() {
        let key = CapabilityKey::generate();
        let rendered = format!("{key:?}");
        let pk_hex: String = key
            .public_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(rendered, format!("CapabilityKey(pub={pk_hex})"));
    }

    #[test]
    fn from_seed_is_deterministic_and_matches_generate_shape() {
        let seed = [7u8; 32];
        let a = CapabilityKey::from_seed(&seed);
        let b = CapabilityKey::from_seed(&seed);
        assert_eq!(a.public_bytes(), b.public_bytes());
        assert_ne!(
            CapabilityKey::generate().public_bytes(),
            a.public_bytes(),
            "generate must not collide with a fixed seed"
        );
    }
}
