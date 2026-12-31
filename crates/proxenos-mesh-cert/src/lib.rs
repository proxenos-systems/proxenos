// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The P-256 mesh DeviceCert (ADR 0011 field model) — **without `mesh_ip`**,
//! format **v3 as of gortyn/1.1 (ADR 0030)**, succeeding the v2 bump of
//! byzantion/5.1 (ADR 0019) and the byzantion/1.2 freeze (the seven-item
//! checklist of ADR 0015 as amended by ADR 0016; every earlier decision
//! stands — the freeze DISCIPLINE continues at v3 verbatim: append-only tags
//! and label constants, reject-unknown verifiers, any further trust-affecting
//! change is a v4 + a new ADR).
//!
//! The v3 bump carries exactly three things (ADR 0030):
//!
//! - **The canonical device-UUID grammar** ([`is_canonical_device_uuid`]):
//!   [`CertPayload::device_uuid`] and every
//!   [`RevocationPayload::revoked_device_uuids`] entry must be the canonical
//!   lowercase-hyphenated UUID string, enforced at mint AND at verify.
//!   Identity returns to ADR 0011 decision 1's phone-minted UUID; names live
//!   on the signing device as petnames, never on the wire.
//! - **Duplicate-binding refusal** at [`AuthorizedSet::from_snapshot`]: one
//!   `EndpointId` or one capability key admitted under two distinct
//!   `device_uuid`s refuses the whole snapshot (up from unchecked) — under
//!   phone-allocated identity that state is always a composition bug or an
//!   attempted identity split.
//! - **Per-type v3 domain labels** ([`CERT_DOMAIN_LABEL_V3`] /
//!   [`SNAPSHOT_DOMAIN_LABEL_V3`] / [`REVOCATION_DOMAIN_LABEL_V3`]),
//!   appended beside the v2 constants per the append-only label rule.
//!
//! The v2 bump carried exactly two things (ADR 0019):
//!
//! - **Signature domain separation** (`future/0042` discharged whole): every
//!   root-signed type — cert, snapshot, revocation — signs
//!   `LABEL || payload_bytes` under a per-type, per-version, NUL-terminated
//!   label ([`CERT_DOMAIN_LABEL`] / [`SNAPSHOT_DOMAIN_LABEL`] /
//!   [`REVOCATION_DOMAIN_LABEL`] — the capability-envelope precedent).
//!   Cross-type confusion is now blocked by construction, not by the v1
//!   field-layout accident. The wire containers (`{payload, sig}`) are
//!   unchanged; the capability envelope is untouched
//!   ([`ENVELOPE_FORMAT_VERSION`] stays 1 — already domain-separated).
//! - **The authorized relay set** ([`RelayEntry`],
//!   [`SnapshotPayload::relays`] at tag 6): the phone-signed ceiling on whose
//!   relay infrastructure may observe the ADR 0012 §2 conceded metadata
//!   envelope. Relay entries are authorization + service metadata, **never
//!   mesh peers**; the EMPTY set is the LAN-only posture, signed and explicit.
//!
//! Verifiers are **strict v3-only**: v1 and v2 artifacts refuse loudly by
//! name (`Unsupported…FormatVersion`, the consumer keeps its installed set) —
//! the committed v1 AND v2 golden vectors are retained as executable refusal
//! fixtures.
//!
//! Per ADR 0015: the cert binds the Ed25519 iroh `EndpointId` as the
//! transport-identity slot; the addressing anchor is
//! `DeviceCert-signs-EndpointId` (no overlay IP). The slot is **type-tagged**
//! ([`CertPayload::transport_key_kind`]) so the transport-reversibility hedge
//! is real at the format level: a hypothetical WireGuard-fallback X25519 key
//! is byte-indistinguishable from an Ed25519 key without it. `role`,
//! `chain_depth`, `allowed_routes` are retained reserved authorization fields;
//! the `capability_pubkey` is the **distinct** `future/0022` slot (never the
//! same key as the transport `EndpointId` — enforced at mint AND verify).
//! Root signing is P-256/ECDSA, deterministic (RFC 6979, `ecdsa`'s default) —
//! the software stand-in for the phone Secure Enclave root (ADR 0011); a real
//! platform secure element signs through the external-signer mint API
//! ([`ExternalKeyCustody`], [`external_cert_signing_bytes`] — byzantion/1.5,
//! moved to signing-bytes names at byzantion/5.1): the stamping discipline
//! stays in this crate, only the signature comes from outside. This crate is deliberately iroh-free (pure trust logic); the
//! transport that consumes it lives behind `proxenos-ipc`'s `mesh` feature.
//!
//! The byzantion/1.2 freeze items this crate enforces:
//!
//! - **⑥ key provenance** ([`CertPayload::key_provenance`]): a closed-enum tag
//!   describing the custody class of the **issuing** key (self-attested by the
//!   signer — ADR 0016 as clarified by the byzantion/1.2 spec). Mint-stamped,
//!   never caller-supplied; unknown values are rejected — fail closed. Which
//!   values a verifier *accepts* is the explicit [`VerifierPolicy`]
//!   (`Production` never accepts `dev_software`); the policy selects verifier
//!   strictness only, never which cryptography runs.
//! - **⑦ issuer chain** ([`CertPayload::issuer_key_sec1`]): every cert names
//!   its issuer explicitly (the root self-roots — no empty sentinel), and
//!   [`verify_cert`] runs a real chain walk: resolve the claim **byte-equal**
//!   against the pinned trust anchor, then verify with the **resolved pinned**
//!   key. The claim is never a key source. v1 input has no intermediates, so
//!   the walk terminates in one step and `chain_depth` must be 1.
//! - **⑤ the signed, authority-scoped snapshot epoch** ([`SignedSnapshot`]):
//!   membership state travels as ONE root-signed blob — epoch, cert set, and
//!   revocation are atomic, so an untrusted cache cannot serve new revocation
//!   with an old cert set. [`AuthorizedSet::from_snapshot`] hard-errors on an
//!   outer-signature/authority/version failure (the consumer keeps its
//!   installed set — installing empty on tamper would hand a tamperer a
//!   mesh-wide DoS lever); rollback resistance is the **caller's**
//!   install-iff-greater check on [`AuthorizedSet::epoch`].
//!
//! Revocation is **device-scoped** (ADR 0011 decision 1: the identity is the
//! stable device UUID; keys are rotatable *attributes* of it) — revoking a
//! device invalidates every cert bound to that UUID without the phone having
//! to enumerate every `EndpointId` it ever issued. **Cert-hash-scoped
//! revocation was DECLINED at byzantion/1.2** (freeze item ②): retiring a
//! superseded cert is *omitting it from the next snapshot* — its `EndpointId`
//! leaves the set at epoch N+1, atomically with provisioning the replacement,
//! and epoch monotonicity blocks resurrection-by-replay. A second revocation
//! namespace would cost verifier/coordinator/phone-UX coherence forever for a
//! case membership enumeration already covers. **Recorded revisit trigger:**
//! the first presentation-based verification flow — a verifier trusting a
//! directly-presented cert without consulting current snapshot membership
//! (offline verification; `future/0038` depth-≥2 org flows) — where
//! absence-from-snapshot stops meaning "retired". Re-openable as a snapshot
//! `format_version` bump (old verifiers reject-unknown and fail closed).
//!
//! Graduated from `spikes/iroh-mesh` (the recorded H1/H9 evidence).
//!
//! Since byzantion/3.1 this crate also carries the **signed capability
//! envelope** ([`CapabilityEnvelope`] and friends in the `envelope` module —
//! the `future/0022` seam made real): a domain-separated Ed25519 artifact
//! signed by the cert's distinct tag-9 capability key, golden-vectored beside
//! the cert vectors. The frozen cert/snapshot format above is UNTOUCHED by it.
#![deny(missing_docs)]

use std::collections::{HashMap, HashSet};

use p256::ecdsa::signature::{Signer, Verifier};
use p256::ecdsa::{Signature, SigningKey, VerifyingKey};
use prost::Message;
use sha2::{Digest, Sha256};

mod connect_token;
mod envelope;
mod grant;
mod relay_registration;
mod subscribe_bind;
mod voucher;

pub use connect_token::{
    CONNECT_TOKEN_FORMAT_VERSION, CONNECT_TOKEN_MAX_LEN, ConnectTokenError, decode_connect_token,
    encode_connect_token,
};
pub use envelope::{
    CapabilityEnvelope, CapabilityEnvelopePayload, CapabilityKey, ENVELOPE_DEFAULT_TTL_SECS,
    ENVELOPE_DOMAIN_LABEL, ENVELOPE_FORMAT_VERSION, ENVELOPE_FORWARD_SKEW_SECS,
    ENVELOPE_MAX_VALIDITY_SECS, EnvelopeError, FLEET_VIEW_ENVELOPE_TTL_SECS,
    INFERENCE_ENVELOPE_TTL_SECS, VerifiedEnvelope, mint_envelope, verify_envelope,
};
pub use grant::{
    ALL_GRANT_PROFILES, ALL_GRANT_SET_PROFILES, CurrentGrantRecord, GRANT_CLASS_INFERENCE_EGRESS,
    GRANT_CLASS_PRIVILEGED_COMMAND, GRANT_CLASS_SSH_ADMISSION, GRANT_CLASS_SSH_SIGNING,
    GRANT_FORMAT_VERSION_V1, GRANT_INFERENCE_EGRESS_DOMAIN_LABEL_V1,
    GRANT_INFERENCE_EGRESS_PROFILE_V1, GRANT_MAX_BINDING_BYTES, GRANT_MAX_ID_BYTES,
    GRANT_MAX_VALIDITY_SECS, GRANT_PRIVILEGED_COMMAND_DOMAIN_LABEL_V1,
    GRANT_PRIVILEGED_COMMAND_PROFILE_V1, GRANT_SET_DOMAIN_LABEL_V1, GRANT_SET_FORMAT_VERSION_V1,
    GRANT_SET_MAX_RECORDS, GRANT_SET_MAX_SEQ, GRANT_SET_PROFILE_V1,
    GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1, GRANT_SSH_ADMISSION_PROFILE_V1,
    GRANT_SSH_SIGNING_DOMAIN_LABEL_V1, GRANT_SSH_SIGNING_PROFILE_V1, GrantError, GrantProfile,
    GrantRecord, GrantRecordPayload, GrantSet, GrantSetPayload, GrantSetProfile,
    GrantSetRootSignature, GrantSignatureSuite, MINT_CURRENT_GRANT_PROFILES,
    MINT_CURRENT_GRANT_SET_PROFILE, SUPPORTED_GRANT_PROFILES, SUPPORTED_GRANT_SET_PROFILES,
    VerifiedGrantRecord, VerifiedGrantSet, assemble_grant_record, assemble_grant_set,
    grant_record_signing_bytes, grant_set_root_signature, grant_set_signing_bytes,
    is_canonical_grant_id, mint_current_grant_set_profile, resolve_grant_profile,
    resolve_grant_set_profile, resolve_mint_current_grant_profile, verify_grant_record,
    verify_grant_set,
};
pub use relay_registration::{
    RELAY_REGISTRATION_DOMAIN_LABEL, RELAY_REGISTRATION_NONCE_LEN, RelayRegistrationAction,
    RelayRegistrationError, relay_registration_signing_bytes,
};
pub use subscribe_bind::{
    SUBSCRIBE_BIND_DOMAIN_LABEL, SUBSCRIBE_BIND_NONCE_LEN, SubscribeBindError,
    subscribe_bind_signing_bytes,
};
pub use voucher::{
    RelayVoucher, RelayVoucherPayload, VOUCHER_DOMAIN_LABEL, VOUCHER_FORMAT_VERSION,
    VOUCHER_FORWARD_SKEW_SECS, VOUCHER_MAX_VALIDITY_SECS, VOUCHER_TIER_BASIC, VOUCHER_TIER_PREMIUM,
    VOUCHER_TOKEN_MAX_LEN, VerifiedBasicVoucher, VerifiedVoucher, VoucherError, VoucherIssuerKey,
    assemble_voucher, decode_token, encode_token, issuer_key_id_of, mint_voucher, root_pub_hash,
    valid_pub_sec1, verify_basic_voucher, verify_voucher, voucher_signing_bytes,
};

/// The cert-format version this crate mints and validates. Trust-affecting
/// evolution (a new signature algorithm, a new transport-key kind, new
/// semantics for an existing field) is a new version — ADR 0011's sole
/// migration hook; an unknown version is rejected, never silently ignored.
/// **2 as of byzantion/5.1 (ADR 0019)**: the signed message gained the
/// [`CERT_DOMAIN_LABEL`] prefix; v1 certs refuse loudly by name.
/// **3 as of gortyn/1.1 (ADR 0030)**: `device_uuid` must satisfy
/// [`is_canonical_device_uuid`] at mint AND at verify (a verify-side grammar
/// restriction is a trust-affecting strictness change), and the signed
/// message moved to the [`CERT_DOMAIN_LABEL_V3`] prefix; v1/v2 certs refuse
/// loudly by name.
pub const FORMAT_VERSION: u32 = 3;

/// The snapshot-format version [`MeshRoot::sign_snapshot`] stamps and
/// [`AuthorizedSet::from_snapshot`] validates. Versioned from birth,
/// reject-unknown (ADR 0011's principle) — this is also freeze item ②'s
/// reversibility hook and the future channel for chain intermediates.
/// **2 as of byzantion/5.1 (ADR 0019)**: the signed message gained the
/// [`SNAPSHOT_DOMAIN_LABEL`] prefix and the payload gained the
/// authorized-relay set ([`SnapshotPayload::relays`], tag 6); v1 snapshots
/// refuse loudly by name.
/// **3 as of gortyn/1.1 (ADR 0030)**: every `revoked_device_uuids` entry must
/// satisfy [`is_canonical_device_uuid`], duplicate endpoint/capability-key
/// bindings refuse the whole snapshot at rebuild, and the signed message
/// moved to the [`SNAPSHOT_DOMAIN_LABEL_V3`] prefix; v1/v2 snapshots refuse
/// loudly by name.
pub const SNAPSHOT_FORMAT_VERSION: u32 = 3;

// NOTE: domain labels are per-type, per-version, NUL-terminated, and
// APPEND-ONLY-VERSIONED (the ENVELOPE_DOMAIN_LABEL precedent): a v3 appends
// NEW constants beside these — an existing label value is never edited.

/// Unicode 17.0's complete union of `General_Category=Format` and
/// `Default_Ignorable_Code_Point`.
///
/// Sources: `https://www.unicode.org/Public/17.0.0/ucd/DerivedCoreProperties.txt`
/// and `https://www.unicode.org/Public/17.0.0/ucd/extracted/DerivedGeneralCategory.txt`.
///
/// The literal table is deliberate: using a toolchain's evolving Unicode table
/// would silently change which already-signed v1 bindings a verifier accepts
/// after a compiler upgrade. This is only the formatting/invisibility guard;
/// it does not settle the separate normalization and confusable-character
/// policy.
fn is_format_or_default_ignorable(c: char) -> bool {
    matches!(
        c,
        '\u{00ad}'
            | '\u{034f}'
            | '\u{0600}'..='\u{0605}'
            | '\u{061c}'
            | '\u{06dd}'
            | '\u{070f}'
            | '\u{0890}'..='\u{0891}'
            | '\u{08e2}'
            | '\u{115f}'..='\u{1160}'
            | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff0}'..='\u{fffb}'
            | '\u{110bd}'
            | '\u{110cd}'
            | '\u{13430}'..='\u{1343f}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

/// Whether every scalar in `value` is allowed in a grant-v1 string field,
/// under a **frozen** character rule.
///
/// The normative rule is exactly: refuse **Unicode 17.0 `Cf ∪
/// Default_Ignorable_Code_Point` (unassigned DICP scalars included), plus
/// `Cc`, plus U+2028 and U+2029.** It is frozen at that version deliberately —
/// deriving it from a toolchain's or platform's current Unicode tables would
/// silently change which already-signed artifacts verify after an upgrade.
/// The machine-readable refused set is committed at
/// `tests/vectors/grant-v1-refused-scalars.json` (UCD-derived, compared
/// against this predicate over every scalar); a second implementation
/// conforms to THAT file, never to its host's idea of the same properties.
///
/// A cross-language implementation (the Swift approval surface) must:
/// iterate **Unicode scalars** (Swift `String.unicodeScalars`, never
/// grapheme-cluster `Character`s, which can hide a refused scalar inside an
/// accepted cluster); apply **no normalization and no case folding** before
/// the check; take `Cc` as the two literal intervals U+0000–001F and
/// U+007F–009F; reject U+2028/U+2029 explicitly; and include the table's
/// unassigned `Default_Ignorable_Code_Point` scalars.
///
/// **Never edit this predicate for a later format.** Add a new, separately
/// named one; editing this changes the meaning of bytes already signed.
///
/// It is a character rule only: it does not check emptiness, length, spaces,
/// case, or confusability. Callers own those — the name is deliberately
/// format-scoped, not "renderable": a value passing this check can still be
/// whitespace-only or a cross-script homoglyph. Refusing the invisible class
/// keeps a rendered approval line from lying about itself; it does not make
/// the line trustworthy. Confusable-glyph attacks (Cyrillic `\u{43e}` against
/// Latin `o`) remain open here — closing those needs a positive charset
/// grammar at enrollment, which is a separate decision over a frozen format.
///
/// Lives here, in the crate that owns the signed formats, so the grant plane
/// and this one cannot drift into two divergent security tables.
pub fn grant_v1_string_has_allowed_scalars(value: &str) -> bool {
    !value.chars().any(|c| {
        // Cc as literal frozen intervals, not `char::is_control()` — no libstd
        // Unicode property participates in a frozen predicate.
        matches!(
            c,
            '\u{0000}'..='\u{001f}' | '\u{007f}'..='\u{009f}' | '\u{2028}' | '\u{2029}'
        ) || is_format_or_default_ignorable(c)
    })
}

/// Whether `value` is the canonical device-UUID string ADR 0030 decision 1
/// pins for format v3: exactly 36 bytes — 32 lowercase ASCII hex digits plus
/// `-` at byte offsets 8, 13, 18, and 23 (the 8-4-4-4-12 grouping).
///
/// **Shape-only, deliberately version-nibble-agnostic**: the RFC 9562
/// version/variant bits are an *allocation* policy (the phone mints v4
/// UUIDs), not a format property — checking them here would make a future
/// allocation change a format change. The nil UUID passes; uppercase,
/// compact (32-char), braced, and URN spellings all refuse — a parser's
/// acceptance of alternate spellings does not make those bytes canonical
/// (the `subject_user` precedent, whose grammar this is byte-for-byte).
///
/// A cross-language implementation (the Swift approval surface) must check
/// the BYTES of the exact string: no normalization, no case folding, no
/// round-trip through a platform UUID type (a lenient parser plus re-render
/// silently accepts non-canonical spellings). Enforced at mint AND at verify
/// for [`CertPayload::device_uuid`] and every
/// [`RevocationPayload::revoked_device_uuids`] entry (format v3), and on the
/// grant plane's four device_uuid positions (ADR 0030 decision 10; the fleet
/// re-enrolled under phone-allocated UUIDs at epoch 18).
pub fn is_canonical_device_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                *byte == b'-'
            } else {
                byte.is_ascii_digit() || matches!(*byte, b'a'..=b'f')
            }
        })
}

/// Whether `bytes` is a capability key slot ([`CertPayload::capability_pubkey`],
/// tag 9) this validator will bind: exactly 32 bytes, a canonical Ed25519
/// compressed encoding that decompresses to a curve point, and a point of
/// **exactly** prime order L.
///
/// The order condition is what makes the slot an authenticator rather than
/// decoration, and it takes both clauses:
///
/// - `!is_weak()` rejects the 8 low-order points. Under a low-order `A` the
///   cofactorless verification equation `[S]B = R + [k]A` is satisfied by
///   `S = 0, R = A` for ANY message — a 64-byte constant forgery requiring no
///   private key. The identity point is the zero-work case; the other seven
///   need a handful of grinding attempts. Note **all-zeros is not inert**:
///   `y = 0` decompresses to a point of order 4, so a zeroed provisioning
///   buffer lands here by bug, not only by malice.
/// - `is_torsion_free()` rejects mixed-order points `A + T`. These are NOT
///   low-order and `verify_strict` accepts them, yet ~1 in 8 of the honest
///   holder-of-`A`'s signatures also verifies under `A + T` — and `A + T`
///   differs bytewise from `A`, so the duplicate-binding refusal in
///   [`AuthorizedSet::from_snapshot`] does not see it either.
///
/// Neither clause implies the other: the identity IS torsion-free (it is the
/// neutral element of every subgroup), and a mixed-order point is not weak.
///
/// An honestly generated key is `[s]B` and therefore always passes. Enforced
/// at mint AND at verify (the [`is_canonical_device_uuid`] discipline), so a
/// raw root-signed payload that never passed a mint guard still fails. The
/// caller applies it only to a NON-EMPTY slot — an absent capability key is a
/// fielded shape (pre-epoch-4 certs), refused later and by name at
/// `EnvelopeError::IssuerHasNoCapabilityKey`.
pub fn is_valid_capability_pubkey(bytes: &[u8]) -> bool {
    let Ok(compressed) = <[u8; 32]>::try_from(bytes) else {
        return false;
    };
    let Ok(vk) = ed25519_dalek::VerifyingKey::from_bytes(&compressed) else {
        return false;
    };
    !vk.is_weak() && vk.to_edwards().is_torsion_free()
}

/// The hash-domain label for [`confirmation_words`]: the digest input is
/// `CONFIRMATION_WORDS_DOMAIN_LABEL || uuid_ascii`, never the bare UUID — so
/// a future second rendering of the same identifier is a NEW label
/// (a words-v2), not a silent construction change (ADR 0030 decision 4 as
/// amended). Not a *signing* label — nothing signs under it — but it lives in
/// [`ALL_DOMAIN_LABELS`] so the cross-family distinctness guard covers it
/// with the rest.
pub const CONFIRMATION_WORDS_DOMAIN_LABEL: &[u8] = b"proxenos-confirmation-words-uuid-v1\0";

/// The fixed 256-word English list [`confirmation_words`] indexes — the
/// humanhash `DEFAULT_WORDLIST` (public domain / Unlicense), committed as the
/// cross-language contract at `tests/vectors/confirmation-words-v1.json`
/// (words plus derivation vectors; a second implementation conforms to THAT
/// file, and this array is compared against it entry-by-entry in the freeze
/// table — the reason it is `pub`). The list is version-independent shared data: a future words-v2
/// reuses it under a new domain label. It is FROZEN whole — editing an entry
/// silently changes every rendering ever shown.
pub const CONFIRMATION_WORDS: [&str; 256] = [
    "ack",
    "alabama",
    "alanine",
    "alaska",
    "alpha",
    "angel",
    "apart",
    "april",
    "arizona",
    "arkansas",
    "artist",
    "asparagus",
    "aspen",
    "august",
    "autumn",
    "avocado",
    "bacon",
    "bakerloo",
    "batman",
    "beer",
    "berlin",
    "beryllium",
    "black",
    "blossom",
    "blue",
    "bluebird",
    "bravo",
    "bulldog",
    "burger",
    "butter",
    "california",
    "carbon",
    "cardinal",
    "carolina",
    "carpet",
    "cat",
    "ceiling",
    "charlie",
    "chicken",
    "coffee",
    "cola",
    "cold",
    "colorado",
    "comet",
    "connecticut",
    "crazy",
    "cup",
    "dakota",
    "december",
    "delaware",
    "delta",
    "diet",
    "don",
    "double",
    "early",
    "earth",
    "east",
    "echo",
    "edward",
    "eight",
    "eighteen",
    "eleven",
    "emma",
    "enemy",
    "equal",
    "failed",
    "fanta",
    "fifteen",
    "fillet",
    "finch",
    "fish",
    "five",
    "fix",
    "floor",
    "florida",
    "football",
    "four",
    "fourteen",
    "foxtrot",
    "freddie",
    "friend",
    "fruit",
    "gee",
    "georgia",
    "glucose",
    "golf",
    "green",
    "grey",
    "hamper",
    "happy",
    "harry",
    "hawaii",
    "helium",
    "high",
    "hot",
    "hotel",
    "hydrogen",
    "idaho",
    "illinois",
    "india",
    "indigo",
    "ink",
    "iowa",
    "island",
    "item",
    "jersey",
    "jig",
    "johnny",
    "juliet",
    "july",
    "jupiter",
    "kansas",
    "kentucky",
    "kilo",
    "king",
    "kitten",
    "lactose",
    "lake",
    "lamp",
    "lemon",
    "leopard",
    "lima",
    "lion",
    "lithium",
    "london",
    "louisiana",
    "low",
    "magazine",
    "magnesium",
    "maine",
    "mango",
    "march",
    "mars",
    "maryland",
    "massachusetts",
    "may",
    "mexico",
    "michigan",
    "mike",
    "minnesota",
    "mirror",
    "mississippi",
    "missouri",
    "mobile",
    "mockingbird",
    "monkey",
    "montana",
    "moon",
    "mountain",
    "muppet",
    "music",
    "nebraska",
    "neptune",
    "network",
    "nevada",
    "nine",
    "nineteen",
    "nitrogen",
    "north",
    "november",
    "nuts",
    "october",
    "ohio",
    "oklahoma",
    "one",
    "orange",
    "oranges",
    "oregon",
    "oscar",
    "oven",
    "oxygen",
    "papa",
    "paris",
    "pasta",
    "pennsylvania",
    "pip",
    "pizza",
    "pluto",
    "potato",
    "princess",
    "purple",
    "quebec",
    "queen",
    "quiet",
    "red",
    "river",
    "robert",
    "robin",
    "romeo",
    "rugby",
    "sad",
    "salami",
    "saturn",
    "september",
    "seven",
    "seventeen",
    "shade",
    "sierra",
    "single",
    "sink",
    "six",
    "sixteen",
    "skylark",
    "snake",
    "social",
    "sodium",
    "solar",
    "south",
    "spaghetti",
    "speaker",
    "spring",
    "stairway",
    "steak",
    "stream",
    "summer",
    "sweet",
    "table",
    "tango",
    "ten",
    "tennessee",
    "tennis",
    "texas",
    "thirteen",
    "three",
    "timing",
    "triple",
    "twelve",
    "twenty",
    "two",
    "uncle",
    "undress",
    "uniform",
    "uranus",
    "utah",
    "vegan",
    "venus",
    "vermont",
    "victor",
    "video",
    "violet",
    "virginia",
    "washington",
    "west",
    "whiskey",
    "white",
    "william",
    "winner",
    "winter",
    "wisconsin",
    "wolfram",
    "wyoming",
    "xray",
    "yankee",
    "yellow",
    "zebra",
    "zulu",
];

/// The human-confirmation rendering of a canonical device UUID (ADR 0030
/// decision 4, as amended: the humanhash construction over a domain-prefixed
/// digest): SHA-256 over [`CONFIRMATION_WORDS_DOMAIN_LABEL`]` || uuid_ascii`,
/// the first 4 digest bytes each indexing [`CONFIRMATION_WORDS`],
/// hyphen-joined.
///
/// **Presentation-only**: never on the wire, never an identifier, never
/// compared by machines — a confirmation aid so a human can match a seat
/// across surfaces (a phone diff row against seat CLI output) without
/// comparing 36 hex characters. The canonical identity is always the UUID.
///
/// Returns `None` unless `device_uuid` is canonical
/// ([`is_canonical_device_uuid`]): words derived from a non-canonical
/// spelling would silently differ from the canonical form's — exactly the
/// confusion this rendering exists to prevent.
pub fn confirmation_words(device_uuid: &str) -> Option<String> {
    if !is_canonical_device_uuid(device_uuid) {
        return None;
    }
    let digest = Sha256::digest(labeled(
        CONFIRMATION_WORDS_DOMAIN_LABEL,
        device_uuid.as_bytes(),
    ));
    Some(
        digest[..4]
            .iter()
            .map(|b| CONFIRMATION_WORDS[*b as usize])
            .collect::<Vec<_>>()
            .join("-"),
    )
}

/// The hash-domain label for [`key_binding_confirmation_words`] — the second
/// rendering family, SEPARATE from [`CONFIRMATION_WORDS_DOMAIN_LABEL`]'s UUID
/// family by exactly the rule that family's amendment recorded: a second
/// rendering is a NEW label, never a silent construction change (ADR 0030
/// decision 4 as amended). Not a *signing* label — nothing signs under it —
/// but enlisted in [`ALL_DOMAIN_LABELS`] like its sibling.
pub const KEY_BINDING_CONFIRMATION_WORDS_DOMAIN_LABEL: &[u8] =
    b"proxenos-confirmation-words-keybinding-v1\0";

/// The human-confirmation rendering of a seat's KEY BINDING — the
/// `(endpoint_id, capability_pubkey)` pair: SHA-256 over
/// [`KEY_BINDING_CONFIRMATION_WORDS_DOMAIN_LABEL`]` || endpoint_id ||
/// capability_pubkey` (both raw 32 bytes — Ed25519 publics, endpoint first;
/// fixed width, so concatenation needs no length framing), the first **8**
/// digest bytes each indexing the shared [`CONFIRMATION_WORDS`] list,
/// hyphen-joined.
///
/// 8 words where the UUID family renders 4, deliberately: the UUID words
/// guard casual display consistency, while this family exists for the
/// key-substitution residual ADR 0030's approval surface records — a
/// compromised composer grinding keypairs until the words collide. 4 words
/// is 32 bits (a GPU afternoon); 8 is 64 bits, out of practical reach —
/// still modest beside Signal safety numbers, and read once per rotation.
///
/// **A procedure, not a control**: the words close nothing by existing. They
/// let an operator compare "the binding my seat holds" (this rendering, from
/// the seat's live keyfiles) against "the binding this ceremony signs" (the
/// phone's rendering of a key-change row) BEFORE approving — and they work
/// only if that comparison is actually performed.
///
/// The absent-capability-key case is unrepresentable by signature: both
/// halves are required `[u8; 32]`. A caller holding no capability key renders
/// no words — never an empty-segment form, which would invite confirming
/// half an identity.
///
/// **Presentation-only**: never on the wire, never an identifier, never
/// compared by machines. The canonical identity remains the device UUID; the
/// canonical binding remains the key bytes.
pub fn key_binding_confirmation_words(
    endpoint_id: &[u8; 32],
    capability_pubkey: &[u8; 32],
) -> String {
    let mut pair = Vec::with_capacity(64);
    pair.extend_from_slice(endpoint_id);
    pair.extend_from_slice(capability_pubkey);
    let digest = Sha256::digest(labeled(KEY_BINDING_CONFIRMATION_WORDS_DOMAIN_LABEL, &pair));
    digest[..8]
        .iter()
        .map(|b| CONFIRMATION_WORDS[*b as usize])
        .collect::<Vec<_>>()
        .join("-")
}

/// Every domain label this crate uses — the signing labels across every
/// family, every retained superseded version, plus the confirmation-words
/// hash-domain label — the registry the cross-family distinctness guard
/// iterates.
///
/// It exists because that guard used to be a hand-maintained array *beside* the
/// labels, which meant a new signed family could be added without appearing in
/// it — and one was: the whole grant family sat outside the guard, checked only
/// against itself. Exporting the registry from the crate that owns the labels
/// makes membership the default rather than a step someone has to remember, so
/// a family that forgets to enlist here is a family whose separation from every
/// other family was never checked.
///
/// **Append a label here in the same commit that introduces it.** Be precise
/// about what the length pin buys: it catches a new *family* whose author never
/// touched this list, because the asserted count then disagrees — but nothing
/// mechanically proves that every arbitrary `*_DOMAIN_LABEL` constant in the
/// crate appears here. Grant profiles are the deliberate exception: the freeze
/// table derives membership from the append-only `ALL_GRANT_*_PROFILES`
/// registries, so a new or retired grant label cannot escape this list without
/// failing the default gate. Other families still rely on the convention this
/// doc records.
pub const ALL_DOMAIN_LABELS: &[&[u8]] = &[
    CERT_DOMAIN_LABEL,
    CERT_DOMAIN_LABEL_V3,
    SNAPSHOT_DOMAIN_LABEL,
    SNAPSHOT_DOMAIN_LABEL_V3,
    REVOCATION_DOMAIN_LABEL,
    REVOCATION_DOMAIN_LABEL_V3,
    ENVELOPE_DOMAIN_LABEL,
    VOUCHER_DOMAIN_LABEL,
    SUBSCRIBE_BIND_DOMAIN_LABEL,
    RELAY_REGISTRATION_DOMAIN_LABEL,
    GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1,
    GRANT_SSH_SIGNING_DOMAIN_LABEL_V1,
    GRANT_INFERENCE_EGRESS_DOMAIN_LABEL_V1,
    GRANT_PRIVILEGED_COMMAND_DOMAIN_LABEL_V1,
    GRANT_SET_DOMAIN_LABEL_V1,
    CONFIRMATION_WORDS_DOMAIN_LABEL,
    KEY_BINDING_CONFIRMATION_WORDS_DOMAIN_LABEL,
];

/// The **v2** domain-separation label for [`CertPayload`] signatures
/// (byzantion/5.1, ADR 0019) — superseded by [`CERT_DOMAIN_LABEL_V3`] at
/// gortyn/1.1 and retained unedited per the append-only label rule (it is
/// the label the retained v2 refusal fixtures were signed under). The
/// trailing NUL is part of the label.
pub const CERT_DOMAIN_LABEL: &[u8] = b"proxenos-device-cert-v2\0";

/// The domain-separation label for [`CertPayload`] signatures at
/// [`FORMAT_VERSION`] 3 (gortyn/1.1, ADR 0030): the signed message is
/// `CERT_DOMAIN_LABEL_V3 || payload_bytes`, never the bare payload. The
/// trailing NUL is part of the label.
pub const CERT_DOMAIN_LABEL_V3: &[u8] = b"proxenos-device-cert-v3\0";

/// The **v2** domain-separation label for [`SnapshotPayload`] signatures —
/// superseded by [`SNAPSHOT_DOMAIN_LABEL_V3`], retained unedited (see
/// [`CERT_DOMAIN_LABEL`]).
pub const SNAPSHOT_DOMAIN_LABEL: &[u8] = b"proxenos-membership-snapshot-v2\0";

/// The domain-separation label for [`SnapshotPayload`] signatures at
/// [`SNAPSHOT_FORMAT_VERSION`] 3 — see [`CERT_DOMAIN_LABEL_V3`].
pub const SNAPSHOT_DOMAIN_LABEL_V3: &[u8] = b"proxenos-membership-snapshot-v3\0";

/// The **v2** domain-separation label for [`RevocationPayload`] signatures —
/// superseded by [`REVOCATION_DOMAIN_LABEL_V3`], retained unedited (see
/// [`CERT_DOMAIN_LABEL`]).
pub const REVOCATION_DOMAIN_LABEL: &[u8] = b"proxenos-revocation-list-v2\0";

/// The domain-separation label for [`RevocationPayload`] signatures at
/// snapshot format v3 — see [`CERT_DOMAIN_LABEL_V3`]. `RevocationPayload`
/// has no version field of its own (it versions WITH the snapshot it travels
/// inside); its separation is by its own label, not by container — which is
/// also why a v2-labeled revocation inside a hand-assembled v3 snapshot
/// refuses via signature (label mismatch) rather than by name: the
/// snapshot's own version gate refuses whole v2 snapshots by name first.
pub const REVOCATION_DOMAIN_LABEL_V3: &[u8] = b"proxenos-revocation-list-v3\0";

/// [`RelayEntry::roles`] bit: the entry is an authorized RELAY — the only bit
/// v2 mints. Bit 2 (`0b10`) is documented-reserved for a future `coord` role;
/// role-bit growth is a const append, NOT a format bump (the ADR 0016
/// key-provenance token idiom). Verifiers treat unknown bits per-bit
/// ignore-unknown — the fail-closed direction for a GRANT (an old verifier
/// merely declines to use the new service; an entry with NO known bit
/// contributes nothing and drops).
pub const RELAY_ROLE_RELAY: u32 = 1;

/// [`CertPayload::transport_key_kind`] discriminant: the transport-identity
/// slot holds a 32-byte Ed25519 iroh `EndpointId` (ADR 0015). The only kind
/// format-version 1 admits.
pub const TRANSPORT_KEY_ED25519_IROH: u32 = 1;

/// [`CertPayload::key_provenance`]: the issuing key lives in an Apple Secure
/// Enclave (the phone root's v1 custody class).
pub const KEY_PROVENANCE_SE: u32 = 1;

/// [`CertPayload::key_provenance`]: the issuing key lives in Android
/// StrongBox (the phone root's other v1 custody class).
pub const KEY_PROVENANCE_STRONGBOX: u32 = 2;

/// [`CertPayload::key_provenance`]: the issuing key is software-resident (the
/// in-repo [`MeshRoot`]). Never accepted under [`VerifierPolicy::Production`].
pub const KEY_PROVENANCE_DEV_SOFTWARE: u32 = 3;

// NOTE: provenance consts are APPEND-ONLY (anticipated future values — tpm2,
// pkcs11, fido2, piv — are finalized in future/0038). Token growth is NOT a
// format_version bump: an old verifier rejects a new token surgically (its
// known-provenance certs still pass) until upgraded — ADR 0016's intended
// fail-closed. format_version gates changes to the field's *semantics*.

/// The member-cert ceiling N1 (ADR 0028 decision 20): [`verify_cert`] refuses a
/// cert whose `not_after_unix` is more than this, plus
/// [`MEMBER_CERT_CLOCK_SKEW_SECS`], past the verifier's clock. A
/// REMAINING-LIFE bound, not a window: Root mints every cert with
/// `not_before = 0` and the cert carries no signing time, so a window check
/// would refuse every live cert. What a pass guarantees is that expiry is at
/// most N1 + S ahead of THAT verifier's clock.
pub const MEMBER_CERT_MAX_REMAINING_LIFE_SECS: u64 = 90 * 24 * 3600;

/// The ceiling's clock-skew allowance S (N23, ruled 2026-10-18): without it a
/// verifier whose clock runs behind the phone's would refuse a fresh cert of
/// the default lifetime, which equals the ceiling.
pub const MEMBER_CERT_CLOCK_SKEW_SECS: u64 = 86_400;

/// Whether `not_after_unix` is within the ceiling at `now_unix`. A sum that
/// overflows `u64` bounds nothing a `u64` expiry can exceed, so it passes —
/// the check never panics and never wraps into a refusal.
fn within_remaining_life_ceiling(not_after_unix: u64, now_unix: u64) -> bool {
    match now_unix
        .checked_add(MEMBER_CERT_MAX_REMAINING_LIFE_SECS)
        .and_then(|t| t.checked_add(MEMBER_CERT_CLOCK_SKEW_SECS))
    {
        Some(ceiling) => not_after_unix <= ceiling,
        None => true,
    }
}

/// The signed body of a DeviceCert. Canonical bytes = `encode_to_vec()` (prost
/// encodes non-map fields in tag order, deterministic within this impl).
/// Field tags are append-only and **frozen at byzantion/1.2**.
#[derive(Clone, PartialEq, Message)]
pub struct CertPayload {
    /// The 32-byte transport-identity key — under
    /// [`TRANSPORT_KEY_ED25519_IROH`], the Ed25519 iroh `EndpointId`.
    #[prost(bytes = "vec", tag = "1")]
    pub endpoint_id: Vec<u8>,
    /// Stable opaque device identity (ADR 0011 decision 1). Keys are rotatable
    /// attributes of it, not the identity itself; revocation keys on THIS.
    #[prost(string, tag = "2")]
    pub device_uuid: String,
    /// The owning user/seat identity.
    #[prost(string, tag = "3")]
    pub user_id: String,
    /// Retained reserved authorization field (ADR 0015 decision 3).
    #[prost(string, tag = "4")]
    pub role: String,
    /// Chain position. v1 verifiers enforce depth 1 (phone→device); a deeper
    /// chain fails closed until a future `format_version` defines
    /// intermediates (≥2 reserved for `ee/` / `future/0038`).
    #[prost(uint32, tag = "5")]
    pub chain_depth: u32,
    /// Retained reserved authorization field. Under ADR 0015 the semantics are
    /// "CIDRs this node may **proxy egress to**" (application-layer gateway) —
    /// dial-by-`EndpointId` has no packet routing, so the 0011 "route for"
    /// reading no longer exists.
    #[prost(string, repeated, tag = "6")]
    pub allowed_routes: Vec<String>,
    /// Validity upper bound (unix seconds, inclusive).
    #[prost(uint64, tag = "7")]
    pub not_after_unix: u64,
    /// See [`FORMAT_VERSION`]. Stamped by [`MeshRoot::mint`].
    #[prost(uint32, tag = "8")]
    pub format_version: u32,
    /// The **distinct** `future/0022` capability-envelope key slot (Ed25519),
    /// never equal to `endpoint_id` (unifying them would let a forged software
    /// transport key mint capability grants — ADR 0015 decision 4; enforced by
    /// [`MeshRoot::mint`] and [`verify_cert`]).
    #[prost(bytes = "vec", tag = "9")]
    pub capability_pubkey: Vec<u8>,
    /// What kind of key the transport-identity slot holds — the format-level
    /// reversibility hedge (see [`TRANSPORT_KEY_ED25519_IROH`]). Stamped by
    /// [`MeshRoot::mint`]; an unknown kind is rejected at verify.
    #[prost(uint32, tag = "10")]
    pub transport_key_kind: u32,
    /// Validity lower bound (unix seconds, inclusive) — the Nebula field model
    /// carries both bounds; without it a backdated-validity cert is
    /// inexpressible to reject.
    #[prost(uint64, tag = "11")]
    pub not_before_unix: u64,
    /// Freeze item ⑥ (ADR 0016): the custody class of the **issuing** key —
    /// the key whose signature is on this cert, self-attested by the signer
    /// (at depth 1, the mesh root; in a future deeper chain each link
    /// describes its own signer, so the walk learns custody at every level).
    /// A closed enum ([`KEY_PROVENANCE_SE`] / [`KEY_PROVENANCE_STRONGBOX`] /
    /// [`KEY_PROVENANCE_DEV_SOFTWARE`], consts append-only). Stamped by
    /// [`MeshRoot::mint`], never caller-supplied; unknown values are rejected
    /// at verify (fail closed), and which known values are *accepted* is the
    /// caller's explicit [`VerifierPolicy`].
    #[prost(uint32, tag = "12")]
    pub key_provenance: u32,
    /// Freeze item ⑦ (ADR 0016): the SEC1 public key of this cert's issuer —
    /// a **claim, never a key source**. [`verify_cert`] resolves it byte-equal
    /// against the pinned trust anchor and verifies with the resolved pinned
    /// key. The root self-roots explicitly (mint stamps its own public key;
    /// an empty sentinel would special-case depth-1 *out of* the walk and
    /// alias legacy tag-13-less certs to "self-rooted").
    #[prost(bytes = "vec", tag = "13")]
    pub issuer_key_sec1: Vec<u8>,
    // NOTE: there is deliberately NO `mesh_ip` field (ADR 0015 decision 2).
}

/// A DeviceCert = the canonical payload bytes + the P-256 root signature over them.
#[derive(Clone, PartialEq, Message)]
pub struct DeviceCert {
    /// Canonical [`CertPayload`] bytes (the exact signed message).
    #[prost(bytes = "vec", tag = "1")]
    pub payload: Vec<u8>,
    /// P-256/ECDSA signature by the phone-rooted chain over `payload`.
    #[prost(bytes = "vec", tag = "2")]
    pub root_sig: Vec<u8>,
}

/// The signed body of a revocation list. Device-scoped: revoking a UUID
/// invalidates every cert bound to it (past, and future until the UUID leaves
/// the list) — see the crate docs for why this keys on the device rather than
/// on the rotatable `EndpointId`.
#[derive(Clone, PartialEq, Message)]
pub struct RevocationPayload {
    /// **Doc-deprecated at byzantion/1.2** (wire-valid — tags are one-way —
    /// but no consumer enforces it): rollback resistance lives at snapshot
    /// scope on [`SnapshotPayload::epoch`]. [`MeshRoot::sign_snapshot`] stamps
    /// this equal to the snapshot epoch.
    #[prost(uint64, tag = "1")]
    pub seq: u64,
    /// The revoked device UUIDs ([`CertPayload::device_uuid`]).
    #[prost(string, repeated, tag = "2")]
    pub revoked_device_uuids: Vec<String>,
}

/// A revocation list = canonical payload bytes + the P-256 root signature.
#[derive(Clone, PartialEq, Message)]
pub struct RevocationList {
    /// Canonical [`RevocationPayload`] bytes (the exact signed message).
    #[prost(bytes = "vec", tag = "1")]
    pub payload: Vec<u8>,
    /// P-256/ECDSA signature by the phone-rooted chain over `payload`.
    #[prost(bytes = "vec", tag = "2")]
    pub root_sig: Vec<u8>,
}

/// One authorized-relay entry in the phone-signed ceiling (byzantion/5.1,
/// ADR 0019 — `future/0043` §2/§4). Authorization + service metadata, **never
/// a mesh peer**: a relay cannot dial, cannot be dialed as a peer, and never
/// enters admission — the relay data plane stays web-PKI. What the set binds
/// is *whose infrastructure may observe the ADR 0012 §2 conceded metadata
/// envelope*. Field tags are append-only from birth; any
/// authorization-semantic field growth is a format bump (a future *advisory*
/// field is an additive append).
#[derive(Clone, PartialEq, Message)]
pub struct RelayEntry {
    /// The stable human handle — the diff/display/selection key (URLs may
    /// rotate under a name by ceremony). Mint requires the grant-id grammar
    /// and uniqueness ([`relay_set_input_errors`]).
    #[prost(string, tag = "1")]
    pub name: String,
    /// The enforcement key: signed as the exact string, compared seat-side as
    /// parsed-URL equality, never raw strings. Mint enforces the canonical
    /// form (https, non-empty host, no trailing dot, no
    /// userinfo/query/fragment; unique after parse), a DNS-name or IPv4 host
    /// and the canonical spelling ([`relay_set_input_errors`]); verify
    /// enforces the form only, so an entry signed before the input rule keeps
    /// its meaning.
    #[prost(string, tag = "2")]
    pub url: String,
    /// Closed bitflags ([`RELAY_ROLE_RELAY`] is the only bit v2 mints; bit 2
    /// documented-reserved for `coord`). Builders force-stamp — the proto3
    /// default 0 grants nothing, so a builder bypass fails closed.
    #[prost(uint32, tag = "3")]
    pub roles: u32,
    /// Advisory display/grouping tag (e.g. `eu-fsn1`), never enforcement.
    /// Empty = unspecified; otherwise mint requires the grant-id grammar.
    #[prost(string, tag = "4")]
    pub region: String,
}

/// The signed body of a membership snapshot (freeze item ⑤): epoch, cert set,
/// and revocation as ONE atomic signed unit — a cache cannot mix-and-match new
/// revocation with an old cert set. Inner artifacts keep their individual
/// signatures (shapes append-only; every granularity stays independently
/// verifiable through an untrusted cache). Field tags are append-only —
/// tags 1–5 **frozen at byzantion/1.2**, tag 6 appended at byzantion/5.1
/// under the v2 version bump (the snapshot's one-signature atomicity is what
/// keeps membership and the relay ceiling from skewing under an untrusted
/// cache).
#[derive(Clone, PartialEq, Message)]
pub struct SnapshotPayload {
    /// See [`SNAPSHOT_FORMAT_VERSION`]. Unknown versions are rejected, never
    /// silently ignored — which is also what makes declining cert-hash
    /// revocation reversible (a future field arrives under a version bump and
    /// old verifiers fail CLOSED, never the fail-open trap of a
    /// silently-ignored new revocation field).
    #[prost(uint32, tag = "1")]
    pub format_version: u32,
    /// The authority-scoped monotonic epoch (ADR 0016's tightened ⑤). The
    /// consumer's install-iff-greater check keys on this; authorities publish
    /// from epoch 1 (a fresh consumer starts at 0).
    #[prost(uint64, tag = "2")]
    pub epoch: u64,
    /// The issuing authority's SEC1 public key — the epoch's scoping key and,
    /// like [`CertPayload::issuer_key_sec1`], a **claim, never a key source**:
    /// [`AuthorizedSet::from_snapshot`] matches it byte-equal against the
    /// pinned anchor and verifies with the pinned key. Living inside the
    /// signed payload, it cannot be replayed across authorities.
    #[prost(bytes = "vec", tag = "3")]
    pub authority_key_sec1: Vec<u8>,
    /// Every provisioned device's cert. Individually-invalid certs inside a
    /// validly-signed snapshot drop silently at rebuild (never admitted).
    #[prost(message, repeated, tag = "4")]
    pub certs: Vec<DeviceCert>,
    /// The revocation state as of this epoch, if any device is revoked.
    #[prost(message, optional, tag = "5")]
    pub revocation: Option<RevocationList>,
    /// The authorized-relay ceiling (byzantion/5.1, ADR 0019). Relays-only —
    /// never mesh peers; coordinators are members serving a
    /// self-authenticating artifact and have no authorization for a ceiling
    /// to bind. The EMPTY set is the LAN-only posture, signed and explicit.
    #[prost(message, repeated, tag = "6")]
    pub relays: Vec<RelayEntry>,
}

/// A membership snapshot = canonical [`SnapshotPayload`] bytes + the P-256
/// authority signature over them (mirroring [`DeviceCert`]). **The signature
/// IS the atomicity.**
#[derive(Clone, PartialEq, Message)]
pub struct SignedSnapshot {
    /// Canonical [`SnapshotPayload`] bytes (the exact signed message).
    #[prost(bytes = "vec", tag = "1")]
    pub payload: Vec<u8>,
    /// P-256/ECDSA signature by the issuing authority over `payload`.
    #[prost(bytes = "vec", tag = "2")]
    pub root_sig: Vec<u8>,
}

/// How strict a verifier is about [`CertPayload::key_provenance`] — freeze
/// item ⑥'s "dev/test builds" realized as an explicit runtime posture (a
/// build-time gate is untenable while evidence runs are release binaries on
/// software roots, and a cargo feature would let any crate silently enable
/// acceptance workspace-wide via feature unification).
///
/// Deliberately **no `Default`**: the compiler forces every callsite to state
/// its posture. The policy selects verifier *strictness* only — never which
/// cryptography runs ([`FORMAT_VERSION`] stays the sole algorithm hook).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerifierPolicy {
    /// Reject [`KEY_PROVENANCE_DEV_SOFTWARE`] chains: only hardware-custody
    /// issuers admit. What production mesh code runs unless an explicit dev
    /// config opts in.
    Production,
    /// Additionally accept software-resident issuing keys (the in-repo
    /// [`MeshRoot`]) — dev/test and the pre-hardware evidence runs. Unknown
    /// provenance values are rejected under BOTH policies.
    AllowDevSoftware,
}

/// Why a cert, revocation list, or snapshot failed mint-time validation or
/// verification.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CertError {
    /// The signature does not verify under the resolved pinned key (covers
    /// tampered payloads and signatures by a key other than the claimed —
    /// resolved — issuer, e.g. a forged issuer claim).
    #[error("bad signature (chain to trusted root failed)")]
    BadSignature,
    /// The cert's validity window has not opened yet (`not_before_unix`).
    #[error("cert not yet valid")]
    NotYetValid,
    /// The cert's `not_after_unix` is in the past.
    #[error("cert expired")]
    Expired,
    /// The signed payload bytes do not decode.
    #[error("malformed payload")]
    BadPayload,
    /// The pinned root public key bytes do not parse as SEC1 P-256.
    #[error("malformed root public key")]
    BadRootKey,
    /// The signature bytes are not a valid P-256 signature encoding.
    #[error("malformed signature bytes")]
    BadSignatureEncoding,
    /// The cert's `format_version` is not one this validator implements —
    /// trust-affecting fields gate on the version, never silent-ignore
    /// (ADR 0011 decision 4).
    #[error("unsupported cert format_version")]
    UnsupportedFormatVersion,
    /// The transport-identity slot holds a key kind this validator does not
    /// implement (the type-tagged slot; ADR 0015).
    #[error("unsupported transport_key_kind")]
    UnsupportedTransportKeyKind,
    /// `capability_pubkey` equals `endpoint_id` — the forbidden key-slot
    /// unification (ADR 0015 decision 4): it would escalate the accepted
    /// phone software-key downgrade from "impersonate an endpoint" to
    /// "forge capability grants".
    #[error("capability key slot equals the transport EndpointId (forbidden unification)")]
    UnifiedKeySlots,
    /// `key_provenance` is outside this validator's closed enum — fail closed
    /// (freeze item ⑥; a future custody class is rejected until the verifier
    /// upgrades, without breaking its known-provenance certs).
    #[error("unknown key_provenance (fail closed)")]
    UnknownKeyProvenance,
    /// A `dev_software`-provenance chain under [`VerifierPolicy::Production`].
    #[error("dev_software key provenance rejected under Production policy")]
    DevSoftwareRejected,
    /// The cert's issuer claim does not resolve (byte-equal) to the pinned
    /// trust anchor — including legacy certs minted before byzantion/1.2
    /// (their empty tag-13 resolves to nothing; fail closed, re-mint).
    #[error("issuer claim does not resolve to a pinned trust anchor")]
    UnknownIssuer,
    /// `chain_depth` is not 1. No format version so far defines
    /// intermediates; a deeper chain fails closed until a future
    /// `format_version` defines their shape (freeze item ⑦'s designed
    /// old-verifier behavior).
    #[error("unsupported chain_depth (depth 1 only; intermediates need a future format_version)")]
    UnsupportedChainDepth,
    /// The snapshot's authority claim does not match (byte-equal) the pinned
    /// authority key.
    #[error("snapshot authority claim does not match the pinned authority")]
    SnapshotAuthorityMismatch,
    /// The snapshot's `format_version` is not one this validator implements.
    #[error("unsupported snapshot format_version")]
    UnsupportedSnapshotFormatVersion,
    /// A relay entry failed mint-time validation (the relay input rule,
    /// name/URL uniqueness) — an honest phone never emits a bad entry, so the
    /// builders refuse at the source (the force-stamp discipline). The reason
    /// string is diagnostic, not a stable vocabulary.
    #[error("invalid relay entry at mint: {0}")]
    InvalidRelayEntry(String),
    /// Externally-signed bytes do not start with the expected domain label —
    /// a stale or cross-typed signer output. Marshaling validation, not
    /// trust: the one validator is still verify/from_snapshot.
    #[error("signing bytes do not carry the expected domain label")]
    SigningBytesLabelMismatch,
    /// A `device_uuid` (cert tag 2, or a `revoked_device_uuids` entry) is not
    /// the canonical lowercase-hyphenated UUID string
    /// ([`is_canonical_device_uuid`]) — the format-v3 grammar of ADR 0030
    /// decision 1, enforced at mint AND at verify. An honest phone allocates
    /// and renders canonically, so this is always a composition bug or a
    /// pre-v3 artifact.
    #[error("device_uuid is not the canonical uuid form")]
    NonCanonicalDeviceUuid,
    /// One `EndpointId` is bound under two distinct `device_uuid`s in the
    /// same snapshot (ADR 0030 decision 8). Under phone-allocated identity
    /// this is always a composition bug or an attempted identity split, and
    /// the mix-and-match membership it would create is exactly what the
    /// signed snapshot exists to prevent — the whole snapshot refuses and
    /// the consumer keeps its installed set.
    #[error("one EndpointId is bound to two distinct device_uuids")]
    DuplicateEndpointBinding,
    /// One capability key is bound under two distinct `device_uuid`s in the
    /// same snapshot (ADR 0030 decision 8) — either member could then sign
    /// capability envelopes that verify as the other's. Same refusal shape
    /// as [`CertError::DuplicateEndpointBinding`]; empty capability slots
    /// (no key) never collide.
    #[error("one capability key is bound to two distinct device_uuids")]
    DuplicateCapabilityBinding,
    /// A non-empty `capability_pubkey` is not a 32-byte canonical Ed25519
    /// encoding of a point of exactly prime order
    /// ([`is_valid_capability_pubkey`]). A low-order slot admits a forgery
    /// needing no private key, and a mixed-order one collides with an honest
    /// member's signatures; neither is detectable from the confirmation words,
    /// so the slot is validated structurally at mint AND at verify.
    #[error("capability_pubkey is not a prime-order Ed25519 point")]
    WeakCapabilityKey,
    /// `endpoint_id` is not 32 bytes. Previously deferred to `to_id32` at
    /// set-build, where a malformed endpoint made the whole cert vanish
    /// silently; asserting it here keeps the guarantee with the validator, for
    /// the direct-`verify_cert` callers the crate anticipates.
    #[error("endpoint_id is not a 32-byte iroh EndpointId")]
    MalformedEndpointId,
    /// `not_after_unix` is beyond the remaining-life ceiling
    /// ([`MEMBER_CERT_MAX_REMAINING_LIFE_SECS`] +
    /// [`MEMBER_CERT_CLOCK_SKEW_SECS`]) from `now_unix`. An honest signer never
    /// mints a lifetime over the ceiling, so the likely fault is THIS clock
    /// running behind the signer's — which is why the inputs ride the variant:
    /// the drop WARN reports how far behind, at least.
    #[error(
        "cert expiry is beyond the remaining-life ceiling (90 days plus 1 day of clock skew) \
         from this verifier's clock; this clock may be behind the signer's"
    )]
    RemainingLifeExceedsCeiling {
        /// The cert's signed expiry.
        not_after_unix: u64,
        /// The verifier's clock the ceiling was measured from.
        now_unix: u64,
    },
}

/// A mesh root signer: a P-256 signing key that mints DeviceCerts and signs
/// membership snapshots. The private key never leaves this struct — an
/// untrusted cache redistributes only the signed outputs (the H9 property).
///
/// This is the **software** root (RFC 6979 deterministic ECDSA per ADR 0011),
/// so everything it signs carries [`KEY_PROVENANCE_DEV_SOFTWARE`] — it cannot
/// honestly claim secure-element custody. The phone Secure-Enclave root (H6,
/// byzantion/1.5) replaces it with format-identical cert output stamped
/// [`KEY_PROVENANCE_SE`], built via the external-signer mint API
/// ([`external_cert_signing_bytes`] + [`assemble_cert_from_signing_bytes`]).
pub struct MeshRoot {
    signing: SigningKey,
}

impl MeshRoot {
    /// Generate a fresh software root.
    pub fn generate() -> Self {
        Self {
            signing: <SigningKey as p256::elliptic_curve::Generate>::generate(),
        }
    }

    /// SEC1-encoded root public key — what a peer pins to verify the chain.
    /// These exact bytes are the authority/issuer identity (the canonical
    /// form): a hash key-ID would add a canonical-encoding decision AND a
    /// hashing-conformance surface to every future signer, and a name would
    /// need a signer above the root — circular.
    pub fn root_public_sec1(&self) -> Vec<u8> {
        self.signing.verifying_key().to_sec1_bytes().to_vec()
    }

    /// Mint a DeviceCert over `payload`. The root — not the caller — stamps
    /// `format_version`, `transport_key_kind`, `key_provenance` (always
    /// [`KEY_PROVENANCE_DEV_SOFTWARE`]: a software root cannot honestly claim
    /// SE custody), and `issuer_key_sec1` (its own public key — explicit
    /// self-rooting, never an empty sentinel), and refuses the forbidden
    /// key-slot unification and a non-canonical `device_uuid` (format v3,
    /// ADR 0030) at the source, not just at verify.
    pub fn mint(&self, mut payload: CertPayload) -> Result<DeviceCert, CertError> {
        payload.format_version = FORMAT_VERSION;
        payload.transport_key_kind = TRANSPORT_KEY_ED25519_IROH;
        payload.key_provenance = KEY_PROVENANCE_DEV_SOFTWARE;
        payload.issuer_key_sec1 = self.root_public_sec1();
        if !payload.capability_pubkey.is_empty() && payload.capability_pubkey == payload.endpoint_id
        {
            return Err(CertError::UnifiedKeySlots);
        }
        if !payload.capability_pubkey.is_empty()
            && !is_valid_capability_pubkey(&payload.capability_pubkey)
        {
            return Err(CertError::WeakCapabilityKey);
        }
        if !is_canonical_device_uuid(&payload.device_uuid) {
            return Err(CertError::NonCanonicalDeviceUuid);
        }
        let bytes = payload.encode_to_vec();
        let sig: Signature = self.signing.sign(&labeled(CERT_DOMAIN_LABEL_V3, &bytes));
        Ok(DeviceCert {
            payload: bytes,
            root_sig: sig.to_bytes().to_vec(),
        })
    }

    /// Sign a membership snapshot at `epoch`: certs + revocation as one
    /// atomic root-signed unit (freeze item ⑤). Stamps
    /// [`SNAPSHOT_FORMAT_VERSION`], the authority claim (its own public key),
    /// and — when any device is revoked — an inner [`RevocationList`] whose
    /// doc-deprecated `seq` equals `epoch`. Epoch discipline is the caller's:
    /// publish monotonically from 1. Refuses
    /// ([`CertError::NonCanonicalDeviceUuid`]) a revocation entry that is not
    /// the canonical UUID form — the mint half of the format-v3 grammar
    /// (fallible since gortyn/1.1 for exactly this reason).
    ///
    /// The relay ceiling is EMPTY (the LAN-only posture) — the shape every
    /// pre-phase-5 caller meant; a relay-bearing snapshot is
    /// [`sign_snapshot_with_relays`](Self::sign_snapshot_with_relays).
    pub fn sign_snapshot(
        &self,
        epoch: u64,
        certs: &[DeviceCert],
        revoked_device_uuids: &[&str],
    ) -> Result<SignedSnapshot, CertError> {
        self.sign_snapshot_inner(epoch, certs, revoked_device_uuids, Vec::new())
    }

    /// [`sign_snapshot`](Self::sign_snapshot) with an authorized-relay
    /// ceiling (byzantion/5.1, ADR 0019). Entries are validated by the relay
    /// set rule ([`relay_set_input_errors`]) and role-stamped at mint —
    /// malformed input refuses, an honest signer never emits a bad entry.
    pub fn sign_snapshot_with_relays(
        &self,
        epoch: u64,
        certs: &[DeviceCert],
        revoked_device_uuids: &[&str],
        relays: &[RelayEntry],
    ) -> Result<SignedSnapshot, CertError> {
        let stamped = validate_and_stamp_relays(relays)?;
        self.sign_snapshot_inner(epoch, certs, revoked_device_uuids, stamped)
    }

    fn sign_snapshot_inner(
        &self,
        epoch: u64,
        certs: &[DeviceCert],
        revoked_device_uuids: &[&str],
        relays: Vec<RelayEntry>,
    ) -> Result<SignedSnapshot, CertError> {
        let revocation = if revoked_device_uuids.is_empty() {
            None
        } else {
            Some(self.sign_revocation(epoch, revoked_device_uuids)?)
        };
        let payload = SnapshotPayload {
            format_version: SNAPSHOT_FORMAT_VERSION,
            epoch,
            authority_key_sec1: self.root_public_sec1(),
            certs: certs.to_vec(),
            revocation,
            relays,
        };
        let bytes = payload.encode_to_vec();
        let sig: Signature = self
            .signing
            .sign(&labeled(SNAPSHOT_DOMAIN_LABEL_V3, &bytes));
        Ok(SignedSnapshot {
            payload: bytes,
            root_sig: sig.to_bytes().to_vec(),
        })
    }

    /// Sign a revocation list. Private: snapshot signing is the one public
    /// path, so nothing can stamp a `seq` that disagrees with its snapshot's
    /// epoch. Refuses a non-canonical entry (format v3, ADR 0030) — the mint
    /// half; [`verify_revocation`] re-checks independently.
    fn sign_revocation(
        &self,
        seq: u64,
        revoked_device_uuids: &[&str],
    ) -> Result<RevocationList, CertError> {
        if !revoked_device_uuids
            .iter()
            .all(|uuid| is_canonical_device_uuid(uuid))
        {
            return Err(CertError::NonCanonicalDeviceUuid);
        }
        let payload = RevocationPayload {
            seq,
            revoked_device_uuids: revoked_device_uuids.iter().map(|s| s.to_string()).collect(),
        };
        let bytes = payload.encode_to_vec();
        let sig: Signature = self
            .signing
            .sign(&labeled(REVOCATION_DOMAIN_LABEL_V3, &bytes));
        Ok(RevocationList {
            payload: bytes,
            root_sig: sig.to_bytes().to_vec(),
        })
    }

    /// Sign an arbitrary cert payload WITHOUT the mint-time
    /// stamping/validation — test-only, for exercising verify-side rejection
    /// of payloads a well-behaved root would never emit. Signs under the
    /// correct v3 label so exactly the perturbed semantics are under test.
    #[cfg(test)]
    fn sign_raw_for_tests(&self, payload: &CertPayload) -> DeviceCert {
        let bytes = payload.encode_to_vec();
        let sig: Signature = self.signing.sign(&labeled(CERT_DOMAIN_LABEL_V3, &bytes));
        DeviceCert {
            payload: bytes,
            root_sig: sig.to_bytes().to_vec(),
        }
    }

    /// Sign an arbitrary snapshot payload WITHOUT the stamping — test-only,
    /// for exercising verify-side rejection (authority mismatch, alien
    /// versions, tampered inner artifacts under a valid outer signature).
    /// Signs under the correct v3 label, like
    /// [`sign_raw_for_tests`](Self::sign_raw_for_tests).
    #[cfg(test)]
    fn sign_snapshot_raw_for_tests(&self, payload: &SnapshotPayload) -> SignedSnapshot {
        let bytes = payload.encode_to_vec();
        let sig: Signature = self
            .signing
            .sign(&labeled(SNAPSHOT_DOMAIN_LABEL_V3, &bytes));
        SignedSnapshot {
            payload: bytes,
            root_sig: sig.to_bytes().to_vec(),
        }
    }
}

/// The custody class of an **external** (platform secure-element) issuing key
/// — freeze item ⑥ crossing the process/FFI boundary as a CLOSED enum, never
/// a raw `u32` (a numeric custody parameter would let a platform layer stamp
/// arbitrary provenance — the exact hole this API must never grow).
/// [`KEY_PROVENANCE_DEV_SOFTWARE`] is structurally unrepresentable here:
/// software roots use [`MeshRoot`], which stamps it itself; the external path
/// exists precisely for keys this process cannot hold. A future TEE-class
/// custody (ADR 0016's anticipated growth) is a NEW variant over a NEW
/// appended const — never an aliasing of an existing token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExternalKeyCustody {
    /// The issuing key lives in an Apple Secure Enclave
    /// ([`KEY_PROVENANCE_SE`]) — the byzantion/1.5 phone root.
    SecureEnclave,
    /// The issuing key lives in Android StrongBox
    /// ([`KEY_PROVENANCE_STRONGBOX`]) — the planned Android root's hardware
    /// tier. TEE-backed Keystore has NO token and is never aliased here.
    StrongBox,
}

impl ExternalKeyCustody {
    /// The wire provenance token. Private: the closed enum IS the surface.
    fn provenance(self) -> u32 {
        match self {
            Self::SecureEnclave => KEY_PROVENANCE_SE,
            Self::StrongBox => KEY_PROVENANCE_STRONGBOX,
        }
    }
}

/// Build the canonical, ready-to-sign SIGNING BYTES for an external cert
/// signer — [`MeshRoot::mint`]'s stamping discipline with the signature
/// factored out, so the trust logic stays in this crate and only the
/// signature happens on the platform side (Swift/SE now, Kotlin/StrongBox
/// later). Renamed from the v1 `external_cert_payload_bytes` at
/// byzantion/5.1: what it returns is now the LABELED message
/// ([`CERT_DOMAIN_LABEL`]` || payload_bytes`), and the name says so — a
/// stale caller fails at compile/link, loudly.
///
/// Force-stamps `format_version`, `transport_key_kind`, `key_provenance`
/// (from the closed [`ExternalKeyCustody`] — the signer self-attests its
/// custody class per ADR 0016; this crate cannot and does not check the
/// claim), and `issuer_key_sec1` (`issuer_pub_sec1`, the external signer's
/// own public key — explicit self-rooting), exactly as `mint` does; refuses
/// the forbidden key-slot unification and a non-canonical `device_uuid`
/// (format v3, ADR 0030) at the source; and fails fast
/// ([`CertError::BadRootKey`]) on an issuer key that does not parse as SEC1
/// P-256 — a builder must not emit bytes that can never verify.
///
/// The returned bytes are the EXACT message to sign (P-256/ECDSA over
/// SHA-256, 64-byte `r||s`) — the platform signs them opaquely, zero trust
/// logic crosses; reattach the signature with
/// [`assemble_cert_from_signing_bytes`].
pub fn external_cert_signing_bytes(
    mut payload: CertPayload,
    custody: ExternalKeyCustody,
    issuer_pub_sec1: &[u8],
) -> Result<Vec<u8>, CertError> {
    parse_root(issuer_pub_sec1)?;
    payload.format_version = FORMAT_VERSION;
    payload.transport_key_kind = TRANSPORT_KEY_ED25519_IROH;
    payload.key_provenance = custody.provenance();
    payload.issuer_key_sec1 = issuer_pub_sec1.to_vec();
    if !payload.capability_pubkey.is_empty() && payload.capability_pubkey == payload.endpoint_id {
        return Err(CertError::UnifiedKeySlots);
    }
    if !payload.capability_pubkey.is_empty()
        && !is_valid_capability_pubkey(&payload.capability_pubkey)
    {
        return Err(CertError::WeakCapabilityKey);
    }
    if !is_canonical_device_uuid(&payload.device_uuid) {
        return Err(CertError::NonCanonicalDeviceUuid);
    }
    Ok(labeled(CERT_DOMAIN_LABEL_V3, &payload.encode_to_vec()))
}

/// Assemble a [`DeviceCert`] from externally-produced parts: the exact bytes
/// [`external_cert_signing_bytes`] returned and the platform's 64-byte
/// `r||s` signature over them. Validates + strips the known label
/// (marshaling, not trust — a mismatched label means a stale or cross-typed
/// signer output and is an error) and stores the bare payload; every trust
/// decision stays in [`verify_cert`], the one validator.
pub fn assemble_cert_from_signing_bytes(
    signing_bytes: Vec<u8>,
    sig64: Vec<u8>,
) -> Result<DeviceCert, CertError> {
    Ok(DeviceCert {
        payload: strip_label(&signing_bytes, CERT_DOMAIN_LABEL_V3)?,
        root_sig: sig64,
    })
}

/// Build the canonical, ready-to-sign SIGNING BYTES for an external snapshot
/// signer — [`MeshRoot::sign_snapshot_with_relays`]'s shape with the
/// signature factored out (byte-exact parity under a software key: RFC 6979
/// makes the full [`SignedSnapshot`] deterministic). Renamed from the v1
/// `external_snapshot_payload_bytes` at byzantion/5.1 (returns
/// [`SNAPSHOT_DOMAIN_LABEL`]` || payload_bytes`) and gains the relay set —
/// validated + role-stamped at mint exactly like the internal path. Stamps
/// [`SNAPSHOT_FORMAT_VERSION`] and the authority claim (`authority_pub_sec1`,
/// the external signer's own public key), failing fast
/// ([`CertError::BadRootKey`]) on an unparseable key.
///
/// `revocation` embeds an ALREADY-SIGNED [`RevocationList`]. There is
/// deliberately no external revocation-payload builder: the byzantion/1.5
/// provision is epoch 1 with no revocation, so the path has no consumer
/// (recorded trigger: the first phone-driven revocation ceremony — likely
/// coordinator-era).
pub fn external_snapshot_signing_bytes(
    epoch: u64,
    certs: &[DeviceCert],
    revocation: Option<RevocationList>,
    relays: &[RelayEntry],
    authority_pub_sec1: &[u8],
) -> Result<Vec<u8>, CertError> {
    parse_root(authority_pub_sec1)?;
    let relays = validate_and_stamp_relays(relays)?;
    let payload = SnapshotPayload {
        format_version: SNAPSHOT_FORMAT_VERSION,
        epoch,
        authority_key_sec1: authority_pub_sec1.to_vec(),
        certs: certs.to_vec(),
        revocation,
        relays,
    };
    Ok(labeled(SNAPSHOT_DOMAIN_LABEL_V3, &payload.encode_to_vec()))
}

/// Assemble a [`SignedSnapshot`] from externally-produced parts: the exact
/// bytes [`external_snapshot_signing_bytes`] returned and the platform's
/// 64-byte `r||s` signature over them. Validates + strips the known label,
/// like [`assemble_cert_from_signing_bytes`] —
/// [`AuthorizedSet::from_snapshot`] is the validator.
pub fn assemble_snapshot_from_signing_bytes(
    signing_bytes: Vec<u8>,
    sig64: Vec<u8>,
) -> Result<SignedSnapshot, CertError> {
    Ok(SignedSnapshot {
        payload: strip_label(&signing_bytes, SNAPSHOT_DOMAIN_LABEL_V3)?,
        root_sig: sig64,
    })
}

fn strip_label(signing_bytes: &[u8], label: &[u8]) -> Result<Vec<u8>, CertError> {
    signing_bytes
        .strip_prefix(label)
        .map(<[u8]>::to_vec)
        .ok_or(CertError::SigningBytesLabelMismatch)
}

/// The exact signed message for a root-signed type: `label || payload_bytes`
/// (byzantion/5.1, ADR 0019 — the envelope module's `domain_separated` idiom;
/// the envelope keeps its own label and helper).
fn labeled(label: &[u8], payload_bytes: &[u8]) -> Vec<u8> {
    let mut msg = Vec::with_capacity(label.len() + payload_bytes.len());
    msg.extend_from_slice(label);
    msg.extend_from_slice(payload_bytes);
    msg
}

/// The pinned canonical-form rules for a relay URL (the ADR 0019 rider):
/// parseable https URL, non-empty host, no trailing dot (iroh's `RelayUrl`
/// treats `host.` and `host` as DIFFERENT urls), no userinfo/query/fragment.
/// Returns the parsed URL — its normalized form is the uniqueness key
/// (parsed equality, never raw strings).
///
/// Shared by mint AND verify ([`parse_relay_entries`]), so it is never
/// tightened: an already-signed entry must keep the meaning it was installed
/// with. Mint's stricter input rule is [`relay_entry_input_error`], layered
/// on top at mint only.
fn relay_url_canonical(raw: &str) -> Result<url::Url, &'static str> {
    let parsed: url::Url = raw.parse().map_err(|_| "unparseable URL")?;
    if parsed.scheme() != "https" {
        return Err("scheme must be https");
    }
    match parsed.host_str() {
        None | Some("") => return Err("missing host"),
        Some(host) if host.ends_with('.') => return Err("trailing dot in host"),
        Some(_) => {}
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("userinfo not allowed");
    }
    if parsed.query().is_some() {
        return Err("query not allowed");
    }
    if parsed.fragment().is_some() {
        return Err("fragment not allowed");
    }
    Ok(parsed)
}

/// Why one relay entry may not be minted, or `None` when it may: the ONE
/// input rule for a relay's name, address and region, applied by every door
/// that admits a relay entry through the set rule
/// ([`relay_set_input_errors`]), so the doors accept and refuse the same
/// inputs by construction.
///
/// - `name`, and `region` when non-empty (empty = unspecified), are in the
///   grant-id grammar: lowercase ASCII letters and digits in single-hyphen
///   groups, at most [`GRANT_MAX_ID_BYTES`]. These strings head the rows a
///   person approves from, so they get a positive ASCII profile: no
///   invisible and no non-ASCII character passes it (the frozen scalar rule,
///   [`grant_v1_string_has_allowed_scalars`], refuses only the invisible
///   class). ASCII look-alikes (`l` and `1`, `rn` and `m`) still pass; no
///   character rule closes those.
/// - `url` passes the rider's rules (`relay_url_canonical`), its host is a
///   DNS name (lowercase ASCII letters, digits and hyphens in dot-separated
///   labels, `xn--` included, no label starting or ending with a hyphen, at
///   most 63 bytes a label and 253 in all) or a dotted-quad IPv4 address,
///   AND it is already
///   in its canonical spelling: exactly what `url::Url` serializes it to, or
///   that less its final `/` when the path is `/` alone (the spelling every
///   installed relay was signed in). The host inside that serialization is
///   what `proxenos_grants::canonical_endpoint_host` derives (the same parser
///   and IDNA stack; pinned by a parity table in that crate, which depends on
///   this one and so cannot be called from here). So the address that is
///   signed and shown is ASCII, and the key a seat parses is the text the
///   approver read.
///
/// The reason names the field and, for a spelling refusal, the canonical
/// spelling as the fix (always accepted by this function: one correction ends
/// the loop). No reason shows an invisible or non-ASCII character from the
/// entry: the fix is the parser's ASCII spelling, where a look-alike host
/// reads as `xn--…`.
pub fn relay_entry_input_error(name: &str, url: &str, region: &str) -> Option<String> {
    relay_entry_input(name, url, region).err()
}

/// [`relay_entry_input_error`], returning the parsed URL (mint's uniqueness
/// key) on success.
fn relay_entry_input(name: &str, url: &str, region: &str) -> Result<url::Url, String> {
    let grammar = format!(
        "the grant-id grammar: lowercase ASCII letters and digits in hyphen-separated \
         groups, at most {GRANT_MAX_ID_BYTES} bytes"
    );
    if !grant::is_canonical_grant_id(name) {
        return Err(format!("name is not in {grammar}"));
    }
    if !region.is_empty() && !grant::is_canonical_grant_id(region) {
        return Err(format!("region is not in {grammar}"));
    }
    let parsed = relay_url_canonical(url).map_err(|reason| format!("url: {reason}"))?;
    // Checked on the parser's own host, before the spelling, so a suggested
    // spelling always passes this rule: one correction ends the loop.
    // DNS's limits: `url::Url` does not apply them (non-strict WHATWG
    // domain-to-ASCII). The parsed host never ends in a dot (the rider
    // refuses one), so 253 bytes is the whole name's limit.
    let dns_or_ipv4 = match parsed.host() {
        Some(url::Host::Ipv4(_)) => true,
        Some(url::Host::Domain(domain)) => {
            domain.len() <= 253
                && domain.split('.').all(|label| {
                    !label.is_empty()
                        && label.len() <= 63
                        && !label.starts_with('-')
                        && !label.ends_with('-')
                        && label
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                })
        }
        _ => false,
    };
    if !dns_or_ipv4 {
        return Err(
            "url: host is not a DNS name (lowercase letters, digits and hyphens in \
                    dot-separated labels, none starting or ending with a hyphen, at most \
                    63 characters a label and 253 in all) or an IPv4 address"
                .to_string(),
        );
    }
    let serialized = parsed.as_str();
    // `url::Url` always serializes a non-empty path, so a bare host carries
    // a final `/` that iroh's own normalization supplies anyway; the
    // installed relays were signed without it, so that one spelling is the
    // canonical one and the serialization itself is also accepted.
    let canonical = if parsed.path() == "/" {
        serialized.strip_suffix('/').unwrap_or(serialized)
    } else {
        serialized
    };
    if url != canonical && url != serialized {
        return Err(format!(
            "url is not in its canonical spelling; use \"{canonical}\""
        ));
    }
    Ok(parsed)
}

/// Why a relay SET may not be minted, as `(position, reason)` pairs in entry
/// order, 1-based; empty when it may. The ONE set rule every door applies
/// (mint, the phone's request decode through the FFI shim, and both
/// composers): each entry passes [`relay_entry_input_error`]; then, among the
/// entries that passed, names are unique and URLs are unique after parse. A
/// duplicate is named by its position and the earlier position it repeats,
/// never by its text.
pub fn relay_set_input_errors(relays: &[RelayEntry]) -> Vec<(usize, String)> {
    let mut errors = Vec::new();
    let mut names: HashMap<&str, usize> = HashMap::new();
    let mut urls: HashMap<url::Url, usize> = HashMap::new();
    for (index, entry) in relays.iter().enumerate() {
        let position = index + 1;
        let parsed = match relay_entry_input(&entry.name, &entry.url, &entry.region) {
            Ok(parsed) => parsed,
            Err(reason) => {
                errors.push((position, reason));
                continue;
            }
        };
        match names.get(entry.name.as_str()) {
            Some(first) => errors.push((position, format!("name repeats relay entry {first}"))),
            None => {
                names.insert(&entry.name, position);
            }
        }
        match urls.get(&parsed) {
            Some(first) => errors.push((
                position,
                format!("url repeats relay entry {first} after parse"),
            )),
            None => {
                urls.insert(parsed, position);
            }
        }
    }
    errors
}

/// Validate + stamp a relay set at mint: the set rule
/// ([`relay_set_input_errors`]) refuses with its first reason, then every
/// entry is force-stamped `roles = `[`RELAY_ROLE_RELAY`] (caller-supplied
/// roles are overwritten — the mint stamping discipline; the proto3 default 0
/// grants nothing, so a builder bypass fails closed). Malformed input REFUSES
/// — an honest phone never emits a bad entry.
fn validate_and_stamp_relays(relays: &[RelayEntry]) -> Result<Vec<RelayEntry>, CertError> {
    if let Some((position, reason)) = relay_set_input_errors(relays).into_iter().next() {
        return Err(CertError::InvalidRelayEntry(format!(
            "relay entry {position}: {reason}"
        )));
    }
    Ok(relays
        .iter()
        .map(|entry| RelayEntry {
            roles: RELAY_ROLE_RELAY,
            ..entry.clone()
        })
        .collect())
}

/// The verify-side relay parse — fail-closed is ceiling-SHRINK: entries with
/// no known role bit, a non-canonical URL, or a duplicate name (keep-first,
/// deterministic) DROP with a WARN — the individually-invalid-cert idiom
/// applied to the grant direction. Only reached under a validly-signed v2
/// snapshot; an honest phone never emits a droppable entry (mint refuses).
fn parse_relay_entries(relays: &[RelayEntry]) -> Vec<RelayEntry> {
    let mut seen_names: HashSet<&str> = HashSet::new();
    let mut accepted = Vec::with_capacity(relays.len());
    for entry in relays {
        if entry.roles & RELAY_ROLE_RELAY == 0 {
            tracing::warn!(
                name = %entry.name,
                roles = entry.roles,
                "relay entry dropped: no known role bit"
            );
            continue;
        }
        if let Err(reason) = relay_url_canonical(&entry.url) {
            tracing::warn!(
                name = %entry.name,
                url = %entry.url,
                reason,
                "relay entry dropped: non-canonical URL"
            );
            continue;
        }
        if !seen_names.insert(&entry.name) {
            tracing::warn!(
                name = %entry.name,
                "relay entry dropped: duplicate name (keep-first)"
            );
            continue;
        }
        accepted.push(entry.clone());
    }
    accepted
}

fn parse_root(root_public_sec1: &[u8]) -> Result<VerifyingKey, CertError> {
    VerifyingKey::from_sec1_bytes(root_public_sec1).map_err(|_| CertError::BadRootKey)
}

fn verify_sig(vk: &VerifyingKey, msg: &[u8], sig_bytes: &[u8]) -> Result<(), CertError> {
    let sig = Signature::from_slice(sig_bytes).map_err(|_| CertError::BadSignatureEncoding)?;
    vk.verify(msg, &sig).map_err(|_| CertError::BadSignature)
}

/// Verify a DeviceCert chains to the pinned `root_public_sec1` and is valid
/// at `now_unix` under `policy`; return its decoded payload.
///
/// This is the freeze-item-⑦ chain walk: decode → resolve the issuer claim
/// **byte-equal** against the pinned anchor ([`CertError::UnknownIssuer`] on
/// no match — the claim is never a key source) → verify the signature with
/// the **resolved pinned** key → enforce the semantic guards (`format_version`
/// and `transport_key_kind` reject-unknown, `chain_depth` must be 1, the
/// closed provenance enum under `policy`, the validity window, the forbidden
/// key-slot unification, and last the remaining-life ceiling
/// ([`MEMBER_CERT_MAX_REMAINING_LIFE_SECS`]). v1 input has no intermediates, so the walk
/// terminates at the anchor in one step; certs minted before byzantion/1.2
/// (no provenance, empty issuer) fail closed — re-mint, never convert.
///
/// The signature is checked over the RECEIVED payload bytes exactly as
/// carried — never over a re-encoding — so a signature-covered unknown
/// payload field verifies and is semantically inert here: additive appends
/// stay open to future signers (the phone updates on its own cadence), and
/// constraint growth remains a `format_version` bump, the fail-closed
/// direction.
pub fn verify_cert(
    cert: &DeviceCert,
    root_public_sec1: &[u8],
    now_unix: u64,
    policy: VerifierPolicy,
) -> Result<CertPayload, CertError> {
    let payload =
        CertPayload::decode(cert.payload.as_slice()).map_err(|_| CertError::BadPayload)?;
    // The version gate runs BEFORE the signature check (byzantion/5.1): a
    // v1/v2 artifact must refuse loudly BY NAME — under labeled signing it
    // would otherwise surface as BadSignature (the label is what its preimage
    // lacks). Error-code selection on an unverified payload; fail closed
    // either way.
    if payload.format_version != FORMAT_VERSION {
        return Err(CertError::UnsupportedFormatVersion);
    }
    let anchor = parse_root(root_public_sec1)?;
    // Resolution: with a single pinned anchor, "find the anchor whose
    // bytes equal the claim" degenerates to one byte-comparison. A cert
    // validly signed by the pinned root but claiming a different issuer MUST
    // fail here — that this check gates is what the wrong-issuer test proves.
    if payload.issuer_key_sec1.as_slice() != root_public_sec1 {
        return Err(CertError::UnknownIssuer);
    }
    verify_sig(
        &anchor,
        &labeled(CERT_DOMAIN_LABEL_V3, &cert.payload),
        &cert.root_sig,
    )?;
    if payload.transport_key_kind != TRANSPORT_KEY_ED25519_IROH {
        return Err(CertError::UnsupportedTransportKeyKind);
    }
    if payload.chain_depth != 1 {
        return Err(CertError::UnsupportedChainDepth);
    }
    // The v3 grammar (ADR 0030): verify re-checks what mint refuses, so a
    // raw root-signed payload that never passed a mint guard still fails.
    if !is_canonical_device_uuid(&payload.device_uuid) {
        return Err(CertError::NonCanonicalDeviceUuid);
    }
    match payload.key_provenance {
        KEY_PROVENANCE_SE | KEY_PROVENANCE_STRONGBOX => {}
        KEY_PROVENANCE_DEV_SOFTWARE => {
            if policy == VerifierPolicy::Production {
                return Err(CertError::DevSoftwareRejected);
            }
        }
        _ => return Err(CertError::UnknownKeyProvenance),
    }
    if now_unix < payload.not_before_unix {
        return Err(CertError::NotYetValid);
    }
    if payload.not_after_unix < now_unix {
        return Err(CertError::Expired);
    }
    if !payload.capability_pubkey.is_empty() && payload.capability_pubkey == payload.endpoint_id {
        return Err(CertError::UnifiedKeySlots);
    }
    // The key slots are validated structurally HERE, not deferred to their
    // consumers: `endpoint_id` used to be length-checked only incidentally at
    // `to_id32` (set-build), and `capability_pubkey` only at envelope-verify
    // on a different code path. Verify re-checks what mint refuses, so a raw
    // root-signed payload that never passed a mint guard still fails.
    if to_id32(&payload.endpoint_id).is_none() {
        return Err(CertError::MalformedEndpointId);
    }
    if !payload.capability_pubkey.is_empty()
        && !is_valid_capability_pubkey(&payload.capability_pubkey)
    {
        return Err(CertError::WeakCapabilityKey);
    }
    // LAST on purpose: a ceiling refusal then means every other check passed,
    // so the only thing that can change the verdict is the clock (the seat's
    // heal re-verifies the same bytes on exactly that), and a permanent fault
    // is named over this temporary one.
    if !within_remaining_life_ceiling(payload.not_after_unix, now_unix) {
        return Err(CertError::RemainingLifeExceedsCeiling {
            not_after_unix: payload.not_after_unix,
            now_unix,
        });
    }
    Ok(payload)
}

/// Verify a revocation list chains to the root; return its decoded payload.
/// (The revocation shape predates the issuer claim and stays append-only; it
/// travels inside the snapshot, whose authority claim covers the container.
/// It has no version field — it versions WITH the snapshot; its signature is
/// domain-separated by [`REVOCATION_DOMAIN_LABEL_V3`], its own label.)
/// Every entry must be the canonical UUID form (format v3, ADR 0030) — the
/// verify half of the grammar [`MeshRoot::sign_snapshot`] enforces at mint.
/// The signature is checked over the RECEIVED payload bytes exactly as
/// carried, never a re-encoding — load-bearing here because a revocation
/// failure hard-fails its whole snapshot.
pub fn verify_revocation(
    list: &RevocationList,
    root_public_sec1: &[u8],
) -> Result<RevocationPayload, CertError> {
    let anchor = parse_root(root_public_sec1)?;
    verify_sig(
        &anchor,
        &labeled(REVOCATION_DOMAIN_LABEL_V3, &list.payload),
        &list.root_sig,
    )?;
    let payload =
        RevocationPayload::decode(list.payload.as_slice()).map_err(|_| CertError::BadPayload)?;
    if !payload
        .revoked_device_uuids
        .iter()
        .all(|uuid| is_canonical_device_uuid(uuid))
    {
        return Err(CertError::NonCanonicalDeviceUuid);
    }
    Ok(payload)
}

fn to_id32(v: &[u8]) -> Option<[u8; 32]> {
    <[u8; 32]>::try_from(v).ok()
}

/// The validated membership result a peer enforces at connection admission:
/// the set of `EndpointId`s that presented a valid, in-window cert chaining to
/// the pinned root whose **device** is unrevoked. This is the H1 enforcement
/// input and the H9 rebuild target — *distribution* of who is authorized (an
/// untrusted cache serving signed state) is distinct from *enforcement at
/// connection time*, and both funnel through this type.
///
/// The `Default` value (empty, epoch 0) is the fail-closed boot posture:
/// deny-all until the first snapshot installs.
#[derive(Clone, Default, Debug)]
pub struct AuthorizedSet {
    /// Each member's `EndpointId`, with the last second its certificate is good
    /// for ([`MemberRecord::not_after_unix`]). A gate asks for the membership of
    /// every connection it judges, and this map answers without a walk over
    /// `members`.
    ids: HashMap<[u8; 32], u64>,
    /// Per-member cert facts the envelope verifier resolves against
    /// (byzantion/3.1): device UUID → the cert-bound `EndpointId` + the tag-9
    /// capability key. Retained from the same decode pass that builds `ids`
    /// — a member appears in both or neither. Public material only. On a
    /// (pathological) snapshot carrying two certs for one device UUID the
    /// FIRST wins and the second drops entirely (its endpoint never enters
    /// `ids` either) — see [`AuthorizedSet::from_snapshot`]: a `device_uuid` is
    /// both the member name and the seat scope a factor-signed grant names, so
    /// admitting a later cert under an existing name would silently retarget
    /// every grant scoped to it.
    members: HashMap<String, MemberRecord>,
    epoch: u64,
    /// The verified relay ceiling (byzantion/5.1) — see [`Self::relays`].
    relay_entries: Vec<RelayEntry>,
    /// The `not_after_unix` of every cert this build dropped for the
    /// remaining-life ceiling — see [`Self::ceiling_heal_due`].
    ceiling_dropped_not_after: Vec<u64>,
    /// See [`Self::hashes`].
    hashes: Option<SnapshotHashes>,
}

/// What a seat calls its member list by when it compares it with another seat's
/// ([`AuthorizedSet::hashes`]). Both are SHA-256.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapshotHashes {
    /// Of the root's public key (SEC1) that signed the list.
    pub root: [u8; 32],
    /// Of the signed payload, without its wrapper: anybody can change the wrapper and
    /// leave the signature good.
    pub payload: [u8; 32],
}

impl SnapshotHashes {
    /// [`Self::root`] of this public key.
    pub fn root_of(root_public_sec1: &[u8]) -> [u8; 32] {
        Sha256::digest(root_public_sec1).into()
    }

    /// [`Self::payload`] of this list. It says nothing of the signature.
    pub fn payload_of(snapshot: &SignedSnapshot) -> [u8; 32] {
        Sha256::digest(&snapshot.payload).into()
    }
}

/// One authorized member's cert-derived facts (see [`AuthorizedSet::members`]).
#[derive(Clone, Debug)]
pub(crate) struct MemberRecord {
    pub(crate) endpoint_id: [u8; 32],
    pub(crate) capability_pubkey: Vec<u8>,
    /// The member cert's own expiry, retained at gortyn/1.1 for
    /// [`AuthorizedSet::not_after_of`]. A decoded claim from a cert this set
    /// already accepted — no wire, vector, or freeze surface of its own.
    pub(crate) not_after_unix: u64,
}

/// What [`verify_snapshot_root_signature`] reads of a [`SnapshotPayload`] ahead of
/// the signature: the same tags and types, and no other field. prost steps over the
/// rest without decoding it.
#[derive(Clone, PartialEq, Message)]
struct SnapshotHead {
    #[prost(uint32, tag = "1")]
    format_version: u32,
    #[prost(bytes = "vec", tag = "3")]
    authority_key_sec1: Vec<u8>,
}

/// The root's signature over a snapshot, and nothing more. Asked in this order:
/// the payload's version is v3, its authority claim is `root_public_sec1`, the
/// root's signature verifies over the RECEIVED payload bytes, and the payload
/// decodes. No member certificate, revocation list or binding rule is checked,
/// and no clock is read. Returns the decoded payload, so a caller can compare its
/// epoch only after the root has signed it.
///
/// [`CertError::BadPayload`] says that the payload's own fields cannot be told
/// apart (one runs past the end, say), that its version or its authority is of
/// another type, or that a payload with a good signature does not decode.
///
/// [`AuthorizedSet::from_snapshot`] runs exactly this first, so the two can
/// never disagree on what a root-signed snapshot is. The relay's snapshot
/// door uses it on its own to order the root's signature before the epoch
/// (ADR 0028's door amendment, rule 7).
pub fn verify_snapshot_root_signature(
    snapshot: &SignedSnapshot,
    root_public_sec1: &[u8],
) -> Result<SnapshotPayload, CertError> {
    let head =
        SnapshotHead::decode(snapshot.payload.as_slice()).map_err(|_| CertError::BadPayload)?;
    // Version gate BEFORE the signature check — a v1 snapshot refuses
    // loudly BY NAME (see the same ordering note in [`verify_cert`]).
    if head.format_version != SNAPSHOT_FORMAT_VERSION {
        return Err(CertError::UnsupportedSnapshotFormatVersion);
    }
    let anchor = parse_root(root_public_sec1)?;
    if head.authority_key_sec1.as_slice() != root_public_sec1 {
        return Err(CertError::SnapshotAuthorityMismatch);
    }
    verify_sig(
        &anchor,
        &labeled(SNAPSHOT_DOMAIN_LABEL_V3, &snapshot.payload),
        &snapshot.root_sig,
    )?;
    SnapshotPayload::decode(snapshot.payload.as_slice()).map_err(|_| CertError::BadPayload)
}

impl AuthorizedSet {
    /// Rebuild from a root-signed membership snapshot (as an untrusted cache
    /// distributes it), validated against the pinned authority under
    /// `policy`.
    ///
    /// Hard `Err` — the consumer MUST keep its currently-installed set
    /// (installing empty on tamper would hand a tamperer a mesh-wide DoS
    /// lever) — on: an undecodable payload, an unknown snapshot
    /// `format_version`, an authority claim that doesn't match the pinned key
    /// byte-equal, a bad outer signature, an inner revocation list that
    /// fails verification (silently dropping revocation would resurrect
    /// revoked devices — the mix-and-match hole the signed snapshot exists to
    /// close; an honest authority can never produce that state), or — v3,
    /// ADR 0030 decision 8 — one `EndpointId` or one capability key admitted
    /// under two distinct `device_uuid`s (under phone-allocated identity that
    /// is always a composition bug or an attempted identity split; it also
    /// made [`Self::device_uuid_of`] non-deterministic).
    ///
    /// Individually-invalid certs inside a validly-signed snapshot still drop
    /// silently (their `EndpointId` never enters the set) — including a cert
    /// whose `device_uuid` fails the v3 grammar, which mint refuses to
    /// produce. Certs repeating a `device_uuid` already admitted drop
    /// **keep-first with a WARN**, the same rule [`RelayEntry`] names get:
    /// the `device_uuid` is both the member name and the seat scope a
    /// factor-signed grant names, so admitting a second cert under an
    /// existing name would silently retarget every grant scoped to it.
    ///
    /// Rollback resistance is the **caller's** cross-snapshot check on
    /// [`epoch`](Self::epoch): install iff `candidate.epoch() >
    /// installed.epoch()` (a byte-identical re-read is an idempotent no-op; a
    /// fresh consumer starts at 0, authorities publish from 1).
    ///
    /// The outer signature — like every payload verifier in this crate — is
    /// checked over the RECEIVED `snapshot.payload` bytes exactly as carried,
    /// never a re-encoding.
    pub fn from_snapshot(
        snapshot: &SignedSnapshot,
        root_public_sec1: &[u8],
        now_unix: u64,
        policy: VerifierPolicy,
    ) -> Result<Self, CertError> {
        let payload = verify_snapshot_root_signature(snapshot, root_public_sec1)?;
        let mut revoked_devices: HashSet<String> = HashSet::new();
        if let Some(list) = &payload.revocation {
            let rev = verify_revocation(list, root_public_sec1)?;
            revoked_devices.extend(rev.revoked_device_uuids);
        }
        let mut ids = HashMap::new();
        let mut capability_keys: HashSet<Vec<u8>> = HashSet::new();
        let mut members: HashMap<String, MemberRecord> = HashMap::new();
        let mut ceiling_dropped_not_after = Vec::new();
        for cert in &payload.certs {
            // A cert that fails verification DROPS (fail-closed: the member is
            // simply not in the set) rather than refusing the whole snapshot,
            // so one bad cert is never a fleet-wide authorization-DoS lever —
            // the asymmetry the duplicate-binding refusals deliberately break
            // for set-level inconsistencies. It is logged because the silent
            // version of this loop is what made a malformed slot undiagnosable.
            let cert_payload = match verify_cert(cert, root_public_sec1, now_unix, policy) {
                Ok(p) => p,
                Err(
                    err @ CertError::RemainingLifeExceedsCeiling {
                        not_after_unix: not_after,
                        now_unix: now,
                    },
                ) => {
                    // An honest signer mints at most N1 of life, so the
                    // excess over N1 is a lower bound on how far this clock
                    // runs behind the signer's.
                    let behind = not_after
                        .saturating_sub(now)
                        .saturating_sub(MEMBER_CERT_MAX_REMAINING_LIFE_SECS);
                    tracing::warn!(
                        %err,
                        not_after_unix = not_after,
                        now_unix = now,
                        behind_signer_at_least_secs = behind,
                        "snapshot cert dropped: verification failed"
                    );
                    ceiling_dropped_not_after.push(not_after);
                    continue;
                }
                Err(err) => {
                    tracing::warn!(%err, "snapshot cert dropped: verification failed");
                    continue;
                }
            };
            if revoked_devices.contains(&cert_payload.device_uuid) {
                continue;
            }
            // Infallible since verify_cert asserts the length — the fallible
            // `to_id32` here used to be the only place it was checked, which is
            // how a malformed endpoint made a whole cert vanish silently.
            let Some(id) = to_id32(&cert_payload.endpoint_id) else {
                continue;
            };
            // Keep-first on device_uuid, mirroring the relay-entry rule
            // above. A `device_uuid` is the fleet-unique member name AND
            // the seat scope a factor-signed grant names, so
            // last-writer-wins would let a second cert bearing an
            // existing name silently retarget every grant scoped to it —
            // a grant transfer that renders to an approver as a routine
            // key change. Neither the duplicate's endpoint nor its
            // capability key is admitted: honouring the name for one and
            // the endpoint for the other is the mix-and-match state the
            // signed snapshot exists to prevent.
            if members.contains_key(&cert_payload.device_uuid) {
                tracing::warn!(
                    device_uuid = %cert_payload.device_uuid,
                    "cert dropped: duplicate device_uuid (keep-first)"
                );
                continue;
            }
            // Duplicate CURRENT bindings refuse, not tolerate (v3,
            // ADR 0030 decision 8): checked over ADMITTED members —
            // after verify_cert and the revocation skip — because the
            // mix-and-match hazard is among live members. The
            // grant-set precedent argues drops over refusals at
            // verify, but that argument is about courier-assembled
            // artifacts; a snapshot is root-signed by the phone, so a
            // collision is the signer's bug and failing to the
            // previous epoch is the safe state. An EMPTY capability
            // slot means "no key" and never collides.
            // The holder is looked for only to name it in the refusal.
            let holder_of = |held: &dyn Fn(&MemberRecord) -> bool| {
                let holder = members.iter().find(|(_, m)| held(m));
                holder.map_or("", |(uuid, _)| uuid.as_str())
            };
            if ids.contains_key(&id) {
                tracing::error!(
                    device_uuid = %cert_payload.device_uuid,
                    bound_to = %holder_of(&|m| m.endpoint_id == id),
                    "snapshot refused: one EndpointId under two device_uuids"
                );
                return Err(CertError::DuplicateEndpointBinding);
            }
            if !cert_payload.capability_pubkey.is_empty()
                && !capability_keys.insert(cert_payload.capability_pubkey.clone())
            {
                tracing::error!(
                    device_uuid = %cert_payload.device_uuid,
                    bound_to = %holder_of(&|m| m.capability_pubkey == cert_payload.capability_pubkey),
                    "snapshot refused: one capability key under two device_uuids"
                );
                return Err(CertError::DuplicateCapabilityBinding);
            }
            ids.insert(id, cert_payload.not_after_unix);
            members.insert(
                cert_payload.device_uuid,
                MemberRecord {
                    endpoint_id: id,
                    capability_pubkey: cert_payload.capability_pubkey,
                    not_after_unix: cert_payload.not_after_unix,
                },
            );
        }
        Ok(Self {
            ids,
            members,
            epoch: payload.epoch,
            relay_entries: parse_relay_entries(&payload.relays),
            ceiling_dropped_not_after,
            hashes: Some(SnapshotHashes {
                root: SnapshotHashes::root_of(root_public_sec1),
                payload: SnapshotHashes::payload_of(snapshot),
            }),
        })
    }

    /// Whether a cert this set dropped for the remaining-life ceiling would
    /// pass it at `now_unix` — the seat's cue to rebuild from the SAME
    /// installed snapshot bytes (operator ruling D-c, 2026-10-18), so a seat
    /// whose clock ran behind heals when it corrects instead of waiting for a
    /// newer epoch. Arithmetic only: no verify, no log. A ceiling refusal is
    /// `verify_cert`'s last check, so the clock is the only input that moves
    /// the verdict; every other drop stays sticky until a newer epoch. A
    /// dropped cert that has EXPIRED by `now_unix` is never due: the rebuild
    /// would drop it again (as `Expired`) and the heal would audit an
    /// admission that admits nothing.
    pub fn ceiling_heal_due(&self, now_unix: u64) -> bool {
        self.ceiling_dropped_not_after.iter().any(|&not_after| {
            now_unix <= not_after && within_remaining_life_ceiling(not_after, now_unix)
        })
    }

    /// The verified authorized-relay ceiling this set was built from
    /// (byzantion/5.1 — empty for the default set AND for the signed LAN-only
    /// posture; the two are distinguishable by [`epoch`](Self::epoch)).
    /// Entries carry the exact signed URL strings; the seat layer parses them
    /// to `RelayUrl` for enforcement — this crate stays iroh-free.
    pub fn relays(&self) -> &[RelayEntry] {
        &self.relay_entries
    }

    /// The cert-derived facts for `device_uuid`, if it is an authorized
    /// member — the envelope verifier's clause-2/clause-4 resolution source.
    /// Crate-internal: [`verify_envelope`] is the consumer; the two narrow
    /// public accessors below ([`device_uuid_of`](Self::device_uuid_of) /
    /// [`endpoint_of`](Self::endpoint_of)) expose only the device↔endpoint
    /// binding, never the per-member record.
    pub(crate) fn member(&self, device_uuid: &str) -> Option<&MemberRecord> {
        self.members.get(device_uuid)
    }

    /// The device UUID whose installed cert binds `endpoint_id`, if any —
    /// public cert claims only. Added at byzantion/3.2 for the outbound
    /// envelope mint (the issuer stamps its OWN device UUID, resolved from
    /// its endpoint identity against the installed set — the recorded
    /// "caller that needs one").
    pub fn device_uuid_of(&self, endpoint_id: &[u8; 32]) -> Option<&str> {
        self.members
            .iter()
            .find(|(_, m)| &m.endpoint_id == endpoint_id)
            .map(|(uuid, _)| uuid.as_str())
    }

    /// The device UUID whose installed cert binds `endpoint_id`, **and only if
    /// exactly one does** — otherwise `None`, on zero matches and on a tie
    /// alike. Added at gortyn/1.1 for the grant plane, whose consumers must
    /// name the seat a grant is scoped to without ever letting that name depend
    /// on map iteration order.
    ///
    /// On any set this crate will build, the tie branch is unreachable: a v3
    /// snapshot binding one `EndpointId` under two device UUIDs is refused
    /// whole ([`CertError::DuplicateEndpointBinding`], ADR 0030 decision 8), and
    /// v1/v2 snapshots no longer verify at all — so the reverse map is
    /// injective by construction. This returns `None` on a tie anyway, so the
    /// property is local to the lookup rather than inherited from a refusal
    /// several hundred lines away, and a future `format_version` that relaxes
    /// that refusal cannot silently make grant scope order-dependent. It fails
    /// closed either way: an unresolvable seat authorizes nothing.
    ///
    /// This is a claim the caller still has to PROVE. The grant verifier takes
    /// the resolved name and re-checks it forward through
    /// [`endpoint_of`](Self::endpoint_of) against this process's actual
    /// transport identity — see `proxenos_grants::verify`. Resolving backwards
    /// is how a seat *finds* its name; resolving forwards is how it *earns* it.
    pub fn sole_device_uuid_of(&self, endpoint_id: &[u8; 32]) -> Option<&str> {
        let mut matches = self
            .members
            .iter()
            .filter(|(_, m)| &m.endpoint_id == endpoint_id);
        let (uuid, _) = matches.next()?;
        matches.next().is_none().then_some(uuid.as_str())
    }

    /// The cert-bound `EndpointId` for `device_uuid`, if it is an authorized
    /// member — public cert claims only. Added at byzantion/3.2 for the
    /// outbound stoa dial (the caller names a peer by its stable device UUID;
    /// the transport dials the cert-bound endpoint).
    pub fn endpoint_of(&self, device_uuid: &str) -> Option<[u8; 32]> {
        self.members.get(device_uuid).map(|m| m.endpoint_id)
    }

    /// The cert expiry bound to `device_uuid`, if it is an authorized member —
    /// public cert claims only. Added at gortyn/1.1 for the grant plane's
    /// advisory aging band ([`sole_device_uuid_of`](Self::sole_device_uuid_of)'s
    /// class: a runtime lookup over already-verified claims, with no wire,
    /// vector, or freeze surface).
    ///
    /// The band needs it because a grant set that is perfectly fresh against
    /// its own cadence still stops authorizing the moment the seat's OWN cert
    /// lapses — a deadline invisible from the set, which carries no cert
    /// facts at all. `None` is an unenrolled or unbound seat, which the caller
    /// reads as "no second deadline to warn about" rather than as an expiry
    /// of zero.
    pub fn not_after_of(&self, device_uuid: &str) -> Option<u64> {
        self.members.get(device_uuid).map(|m| m.not_after_unix)
    }

    /// Whether `id` presented a valid, in-window cert for an unrevoked device.
    pub fn contains(&self, id: &[u8; 32]) -> bool {
        self.ids.contains_key(id)
    }

    /// Whether `id` is a member AT `now_unix`: in the set, and the cert that
    /// binds it has not lapsed since the set was built (`future/0120`).
    /// [`contains`](Self::contains) answers for the install instant only;
    /// every gate that judges a live peer asks this instead, so a cert that
    /// lapses between snapshot installs ends that member's authorization at
    /// its own `not_after_unix` rather than at the next install or restart.
    ///
    /// The instant is inclusive, exactly as [`verify_cert`] reads it at
    /// install (`not_after_unix < now_unix` is expired). No clock-skew
    /// tolerance: the caller's wall clock decides, so a seat whose clock runs
    /// ahead drops a member early by its skew; a clock stepped backwards
    /// re-admits until it passes the instant again.
    pub fn contains_at(&self, id: &[u8; 32], now_unix: u64) -> bool {
        self.ids
            .get(id)
            .is_some_and(|&not_after| now_unix <= not_after)
    }

    /// Whether `endpoint_id` is a *keyless member*: a member whose installed
    /// cert carries an empty capability slot (coordinator-roles part 1). A
    /// non-member is not keyless; whether it is a member is
    /// [`contains`](Self::contains)'s question, and the admission hook asks
    /// both. Read from this verified set alone, never from a request, a
    /// directory row or the peer.
    pub fn is_keyless(&self, endpoint_id: &[u8; 32]) -> bool {
        self.members
            .values()
            .any(|m| &m.endpoint_id == endpoint_id && m.capability_pubkey.is_empty())
    }

    /// The capability public key of the member that `endpoint_id` binds, empty for a
    /// keyless one; `None` for no member. For a caller that has judged a proof and must
    /// see, when it acts on it, whether the member still has that key (`future/0102`).
    pub fn capability_pubkey_of(&self, endpoint_id: &[u8; 32]) -> Option<&[u8]> {
        self.members
            .values()
            .find(|m| &m.endpoint_id == endpoint_id)
            .map(|m| m.capability_pubkey.as_slice())
    }

    /// Number of authorized endpoints.
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    /// Whether no endpoint is authorized.
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// The verified snapshot epoch this set was built from (`0` for the
    /// default empty set). Callers compare across snapshots to refuse
    /// rollback: install iff `candidate.epoch() > installed.epoch()`.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// The hashes of the root and of the list this set was built from; `None` for the
    /// default empty set, which no list made.
    pub fn hashes(&self) -> Option<SnapshotHashes> {
        self.hashes
    }

    /// Iterate the authorized member `EndpointId`s (unordered).
    ///
    /// Read-only enumeration of the already-verified set — every trust
    /// decision happened in [`from_snapshot`](Self::from_snapshot); this adds
    /// none. byzantion/2.1's consumers: the coordinator's directory prune
    /// (drop non-members on epoch advance) and the daemon's
    /// once-per-peer-per-epoch removal diff (`mesh.peer_removed`).
    pub fn member_ids(&self) -> impl Iterator<Item = &[u8; 32]> {
        self.ids.keys()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    /// A real capability key's public bytes, derived deterministically from
    /// `seed`. An honest key is `[s]B` and so always passes
    /// [`is_valid_capability_pubkey`]; an arbitrary 32-byte filler almost
    /// never does, which is the whole point of the guard — these tests want a
    /// key, not key-shaped bytes.
    fn capability_pub(seed: u8) -> Vec<u8> {
        CapabilityKey::from_seed(&[seed; 32])
            .public_bytes()
            .to_vec()
    }

    /// The Ed25519 identity point (0, 1) compressed: y = 1 little-endian with a
    /// zero x-sign bit. Order 1 — the zero-work forgery case.
    const IDENTITY_POINT: [u8; 32] = {
        let mut b = [0u8; 32];
        b[0] = 1;
        b
    };

    /// An honest key plus a torsion component. NOT low-order, so `verify_strict`
    /// accepts it, and not byte-equal to the honest key, so the duplicate-
    /// capability-binding refusal never sees it — yet ~1 in 8 of the honest
    /// holder's signatures also verify under it. Only `is_torsion_free` rejects
    /// this one.
    fn mixed_order_capability_pub() -> Vec<u8> {
        let honest = ed25519_dalek::VerifyingKey::from_bytes(
            &CapabilityKey::from_seed(&[3u8; 32]).public_bytes(),
        )
        .expect("honest key decompresses")
        .to_edwards();
        // y = 0 decompresses to a point of order 4.
        let torsion = ed25519_dalek::VerifyingKey::from_bytes(&[0u8; 32])
            .expect("all-zeros is a valid order-4 point")
            .to_edwards();
        (honest + torsion).compress().to_bytes().to_vec()
    }

    /// Every capability slot [`is_valid_capability_pubkey`] must refuse, with
    /// the reason each one exists. Shared by the mint/verify refusal arms.
    fn weak_capability_slots() -> Vec<(&'static str, Vec<u8>)> {
        vec![
            ("identity (order 1)", IDENTITY_POINT.to_vec()),
            ("all-zeros (order 4)", vec![0u8; 32]),
            ("mixed order", mixed_order_capability_pub()),
            ("too short", vec![0xAB; 16]),
            ("too long", vec![0xAB; 33]),
            // A VALID key with one trailing byte. The only thing wrong with
            // it is its length, so this is the arm that isolates the length
            // check: truncate-instead-of-refuse would accept it, while every
            // other over-length case would still fail on point validity.
            ("valid key plus a trailing byte", {
                let mut v = capability_pub(5);
                v.push(0x00);
                v
            }),
            // A canonical-length value that is not on the curve at all.
            ("not a curve point", vec![0xFFu8; 32]),
        ]
    }
    const VALID_FROM: u64 = NOW - 3600;
    const VALID_UNTIL: u64 = NOW + 3600;
    const POLICY: VerifierPolicy = VerifierPolicy::AllowDevSoftware;

    /// A mint input: the mint-stamped fields deliberately zeroed so the tests
    /// prove the root — not the caller — stamps them.
    fn payload_for(id: [u8; 32], device: &str) -> CertPayload {
        CertPayload {
            endpoint_id: id.to_vec(),
            device_uuid: device.to_string(),
            user_id: "user".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix: VALID_UNTIL,
            format_version: 0, // stamped by mint
            capability_pubkey: vec![],
            transport_key_kind: 0, // stamped by mint
            not_before_unix: VALID_FROM,
            key_provenance: 0,       // stamped by mint
            issuer_key_sec1: vec![], // stamped by mint
        }
    }

    /// A raw-signing input: every mint-stamped field set to the value a
    /// well-behaved `root` would stamp, for tests that perturb exactly one.
    fn valid_raw_payload(root: &MeshRoot, id: [u8; 32], device: &str) -> CertPayload {
        CertPayload {
            format_version: FORMAT_VERSION,
            transport_key_kind: TRANSPORT_KEY_ED25519_IROH,
            key_provenance: KEY_PROVENANCE_DEV_SOFTWARE,
            issuer_key_sec1: root.root_public_sec1(),
            ..payload_for(id, device)
        }
    }

    fn mint_for(root: &MeshRoot, id: [u8; 32], device: &str) -> DeviceCert {
        root.mint(payload_for(id, device)).unwrap()
    }

    fn snapshot_for(
        root: &MeshRoot,
        epoch: u64,
        members: &[([u8; 32], &str)],
        revoked: &[&str],
    ) -> SignedSnapshot {
        let certs: Vec<_> = members
            .iter()
            .map(|(id, dev)| mint_for(root, *id, dev))
            .collect();
        root.sign_snapshot(epoch, &certs, revoked)
            .expect("sign snapshot")
    }

    #[test]
    fn a_duplicate_device_uuid_is_kept_first_and_its_endpoint_never_admitted() {
        // A device_uuid is the fleet-unique member name AND the seat scope a
        // factor-signed grant names. Under last-writer-wins, a second cert
        // bearing an existing name silently retargets every grant scoped to it
        // — a grant transfer that renders to an approver as a routine key
        // change. Keep-first makes the name permanently bound to its first
        // enrollment; the loser's endpoint must not enter `ids` either, or the
        // set would answer "member" for an endpoint no name resolves to.
        let root = MeshRoot::generate();
        let (first, second) = ([7u8; 32], [8u8; 32]);
        let set = AuthorizedSet::from_snapshot(
            &snapshot_for(
                &root,
                1,
                &[
                    (first, "00000000-0000-4000-8000-0000000000dd"),
                    (second, "00000000-0000-4000-8000-0000000000dd"),
                ],
                &[],
            ),
            &root.root_public_sec1(),
            NOW,
            POLICY,
        )
        .unwrap();

        assert_eq!(set.len(), 1, "one name, one member");
        assert_eq!(
            set.endpoint_of("00000000-0000-4000-8000-0000000000dd"),
            Some(first),
            "first wins"
        );
        assert!(set.contains(&first));
        assert!(
            !set.contains(&second),
            "the loser's endpoint must not be admitted"
        );
        assert_eq!(set.device_uuid_of(&second), None);
    }

    /// The grant plane's aging band reads this to learn the seat's OWN
    /// deadline, which the grant set cannot express.
    #[test]
    fn not_after_of_returns_the_bound_certs_expiry_and_nothing_for_a_stranger() {
        let root = MeshRoot::generate();
        let set = AuthorizedSet::from_snapshot(
            &snapshot_for(
                &root,
                1,
                &[([3u8; 32], "00000000-0000-4000-8000-0000000000e1")],
                &[],
            ),
            &root.root_public_sec1(),
            NOW,
            POLICY,
        )
        .unwrap();

        assert_eq!(
            set.not_after_of("00000000-0000-4000-8000-0000000000e1"),
            Some(VALID_UNTIL)
        );
        assert_eq!(
            set.not_after_of("00000000-0000-4000-8000-0000000000ff"),
            None,
            "a device the snapshot does not bind has no deadline to report — \
             never an expiry of zero"
        );
    }

    /// future/0120: membership at an instant. The set is built while the cert
    /// is in window; `contains` keeps answering for that build, `contains_at`
    /// ends the member at its own expiry, inclusive of the instant. Only the end
    /// is judged: the install gate already refused a cert not yet valid.
    #[test]
    fn contains_at_ends_a_member_at_its_own_expiry() {
        let root = MeshRoot::generate();
        let (member, loser, stranger) = ([3u8; 32], [4u8; 32], [5u8; 32]);
        let set = AuthorizedSet::from_snapshot(
            &snapshot_for(
                &root,
                1,
                &[
                    (member, "00000000-0000-4000-8000-0000000000e1"),
                    (loser, "00000000-0000-4000-8000-0000000000e1"),
                ],
                &[],
            ),
            &root.root_public_sec1(),
            NOW,
            POLICY,
        )
        .unwrap();

        for (id, now, want, why) in [
            (member, NOW, true, "in window at the build"),
            (member, VALID_UNTIL, true, "the expiry instant is inclusive"),
            (member, VALID_UNTIL + 1, false, "lapsed one second after"),
            (member, u64::MAX, false, "far past"),
            (loser, NOW, false, "a dropped duplicate is never a member"),
            (stranger, NOW, false, "a stranger is never a member"),
        ] {
            assert_eq!(set.contains_at(&id, now), want, "{why}");
        }
        assert!(
            set.contains(&member),
            "contains stays the install-time answer"
        );
    }

    #[test]
    fn is_keyless_is_true_only_for_a_member_with_an_empty_slot() {
        let root = MeshRoot::generate();
        let (keyed, keyless, revoked, stranger) = ([3u8; 32], [4u8; 32], [6u8; 32], [5u8; 32]);
        let mut keyed_payload = payload_for(keyed, "00000000-0000-4000-8000-0000000000f1");
        keyed_payload.capability_pubkey = capability_pub(7);
        let certs = vec![
            root.mint(keyed_payload).unwrap(),
            mint_for(&root, keyless, "00000000-0000-4000-8000-0000000000f2"),
            mint_for(&root, revoked, "00000000-0000-4000-8000-0000000000f3"),
        ];
        let snapshot = root
            .sign_snapshot(1, &certs, &["00000000-0000-4000-8000-0000000000f3"])
            .expect("sign snapshot");
        let set =
            AuthorizedSet::from_snapshot(&snapshot, &root.root_public_sec1(), NOW, POLICY).unwrap();

        let rows: [(&str, [u8; 32], bool, bool); 4] = [
            ("a member with a capability key", keyed, true, false),
            ("a member with an empty slot", keyless, true, true),
            (
                "a revoked device: absent, not keyless",
                revoked,
                false,
                false,
            ),
            ("an endpoint no cert binds", stranger, false, false),
        ];
        for (what, id, member, keyless) in rows {
            assert_eq!(set.contains(&id), member, "{what}: membership");
            assert_eq!(set.is_keyless(&id), keyless, "{what}: keylessness");
        }
        assert!(
            !AuthorizedSet::default().is_keyless(&keyless),
            "the deny-all boot posture holds no member, so none is keyless"
        );
    }

    #[test]
    fn sole_device_uuid_of_resolves_the_one_bound_name_and_nothing_else() {
        let root = MeshRoot::generate();
        let (mine, theirs, stranger) = ([3u8; 32], [4u8; 32], [5u8; 32]);
        let set = AuthorizedSet::from_snapshot(
            &snapshot_for(
                &root,
                1,
                &[
                    (mine, "00000000-0000-4000-8000-0000000000e1"),
                    (theirs, "00000000-0000-4000-8000-0000000000e2"),
                ],
                &[],
            ),
            &root.root_public_sec1(),
            NOW,
            POLICY,
        )
        .unwrap();

        assert_eq!(
            set.sole_device_uuid_of(&mine),
            Some("00000000-0000-4000-8000-0000000000e1")
        );
        assert_eq!(
            set.sole_device_uuid_of(&theirs),
            Some("00000000-0000-4000-8000-0000000000e2")
        );
        assert_eq!(
            set.sole_device_uuid_of(&stranger),
            None,
            "an endpoint no cert binds resolves to no seat"
        );
        assert_eq!(
            AuthorizedSet::default().sole_device_uuid_of(&mine),
            None,
            "the deny-all boot posture names no seat"
        );
    }

    #[test]
    fn sole_device_uuid_of_refuses_a_tie_where_device_uuid_of_would_pick_one() {
        // Unreachable through `from_snapshot`: a v3 snapshot binding one
        // EndpointId under two device UUIDs is refused whole
        // (DuplicateEndpointBinding). The set is therefore built by hand — the
        // point of the test is that the LOOKUP fails closed on its own, so a
        // future format_version relaxing that refusal cannot silently make
        // grant scope depend on HashMap iteration order. `device_uuid_of` is
        // asserted alongside to show the two genuinely differ: it answers
        // `Some(one_of_them)`, chosen by iteration.
        let shared = [9u8; 32];
        let mut members = HashMap::new();
        for uuid in [
            "00000000-0000-4000-8000-0000000000f1",
            "00000000-0000-4000-8000-0000000000f2",
        ] {
            members.insert(
                uuid.to_owned(),
                MemberRecord {
                    endpoint_id: shared,
                    capability_pubkey: Vec::new(),
                    not_after_unix: 0,
                },
            );
        }
        let set = AuthorizedSet {
            ids: HashMap::from([(shared, 0)]),
            members,
            epoch: 1,
            relay_entries: Vec::new(),
            ceiling_dropped_not_after: Vec::new(),
            hashes: None,
        };

        assert_eq!(
            set.sole_device_uuid_of(&shared),
            None,
            "a tie names no seat — never one picked by iteration order"
        );
        assert!(
            set.device_uuid_of(&shared).is_some(),
            "the unqualified reverse lookup DOES pick one; that is the \
             difference this method exists for"
        );
    }

    #[test]
    fn member_ids_enumerates_the_verified_set_and_supports_the_removal_diff() {
        let root = MeshRoot::generate();
        let (a, b) = ([1u8; 32], [2u8; 32]);
        let members = [
            (a, "00000000-0000-4000-8000-0000000000da"),
            (b, "00000000-0000-4000-8000-0000000000db"),
        ];
        let old = AuthorizedSet::from_snapshot(
            &snapshot_for(&root, 1, &members, &[]),
            &root.root_public_sec1(),
            NOW,
            POLICY,
        )
        .unwrap();
        let new = AuthorizedSet::from_snapshot(
            &snapshot_for(
                &root,
                2,
                &members,
                &["00000000-0000-4000-8000-0000000000db"],
            ),
            &root.root_public_sec1(),
            NOW,
            POLICY,
        )
        .unwrap();

        let mut old_ids: Vec<_> = old.member_ids().copied().collect();
        old_ids.sort();
        assert_eq!(old_ids, vec![a, b]);

        // The byzantion/2.1 consumer shape: old ∖ new = the departed peers
        // (once per departure, never per connection).
        let removed: Vec<_> = old
            .member_ids()
            .filter(|id| !new.contains(id))
            .copied()
            .collect();
        assert_eq!(removed, vec![b]);
        assert!(AuthorizedSet::default().member_ids().next().is_none());
    }

    #[test]
    fn minted_cert_verifies_and_roundtrips() {
        let root = MeshRoot::generate();
        let id = [7u8; 32];
        let mut p = payload_for(id, "00000000-0000-4000-8000-000000000001");
        p.allowed_routes = vec!["10.0.0.0/8".into()]; // private-address: fixture
        p.capability_pubkey = capability_pub(9);
        // A caller-supplied provenance/issuer must be overwritten by mint —
        // the software root cannot be talked into claiming SE custody.
        p.key_provenance = KEY_PROVENANCE_SE;
        p.issuer_key_sec1 = vec![0xde, 0xad];
        let cert = root.mint(p).unwrap();
        let payload = verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY).unwrap();
        assert_eq!(payload.endpoint_id, id.to_vec());
        assert_eq!(payload.device_uuid, "00000000-0000-4000-8000-000000000001");
        assert_eq!(payload.user_id, "user");
        assert_eq!(payload.role, "member");
        assert_eq!(payload.chain_depth, 1);
        assert_eq!(payload.allowed_routes, vec!["10.0.0.0/8".to_string()]); // private-address: fixture
        assert_eq!(payload.format_version, FORMAT_VERSION);
        assert_eq!(payload.transport_key_kind, TRANSPORT_KEY_ED25519_IROH);
        assert_eq!(payload.capability_pubkey, capability_pub(9));
        assert_eq!(payload.not_before_unix, VALID_FROM);
        assert_eq!(payload.not_after_unix, VALID_UNTIL);
        assert_eq!(payload.key_provenance, KEY_PROVENANCE_DEV_SOFTWARE);
        assert_eq!(payload.issuer_key_sec1, root.root_public_sec1());
    }

    #[test]
    fn tampered_payload_fails() {
        let root = MeshRoot::generate();
        let cert = mint_for(&root, [1u8; 32], "00000000-0000-4000-8000-000000000011");

        // Flip a byte inside the endpoint_id VALUE (tag 1 encodes as
        // [0x0a, 0x20, <32 id bytes>], so index 5 is id byte 3): the payload
        // stays prost-decodable and the issuer claim is untouched, so the
        // failure is exactly the signature check.
        let mut sig_tamper = cert.clone();
        sig_tamper.payload[5] ^= 0x01;
        assert_eq!(
            verify_cert(&sig_tamper, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::BadSignature)
        );

        // Break the first tag byte: undecodable payload.
        let mut decode_tamper = cert;
        decode_tamper.payload[0] = 0xff;
        let res = verify_cert(&decode_tamper, &root.root_public_sec1(), NOW, POLICY);
        assert!(res.is_err(), "undecodable payload must reject, got {res:?}");
    }

    #[test]
    fn validity_window_is_enforced_both_ends() {
        let root = MeshRoot::generate();
        let mut expired = payload_for([2u8; 32], "00000000-0000-4000-8000-000000000012");
        expired.not_after_unix = NOW - 1;
        let cert = root.mint(expired).unwrap();
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::Expired)
        );

        let mut premature = payload_for([3u8; 32], "00000000-0000-4000-8000-000000000013");
        premature.not_before_unix = NOW + 1;
        let cert = root.mint(premature).unwrap();
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::NotYetValid)
        );

        // Both bounds are inclusive by contract: only the exact boundary
        // instant separates the window comparisons from their off-by-ones.
        let mut at_open = payload_for([4u8; 32], "00000000-0000-4000-8000-000000000014");
        at_open.not_before_unix = NOW;
        let cert = root.mint(at_open).unwrap();
        verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY)
            .expect("valid at the not_before instant");

        let mut at_close = payload_for([5u8; 32], "00000000-0000-4000-8000-000000000015");
        at_close.not_after_unix = NOW;
        let cert = root.mint(at_close).unwrap();
        verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY)
            .expect("valid at the not_after instant");
    }

    #[test]
    fn foreign_root_cert_fails_at_issuer_resolution() {
        // A foreign root's mint stamps ITS OWN key as the issuer claim, which
        // does not resolve against our pinned anchor — the walk rejects
        // before any signature check.
        let root = MeshRoot::generate();
        let foreign = MeshRoot::generate();
        let cert = mint_for(&foreign, [3u8; 32], "00000000-0000-4000-8000-000000000013");
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::UnknownIssuer)
        );
    }

    #[test]
    fn forged_issuer_claim_fails_bad_signature() {
        // The claim is never a key source: a cert claiming the pinned root as
        // its issuer but signed by an attacker key resolves fine (the claim
        // matches) and then MUST fail signature verification under the
        // RESOLVED PINNED key — passing would mean we verified against the
        // embedded claim bytes.
        let root = MeshRoot::generate();
        let attacker = MeshRoot::generate();
        let mut forged =
            valid_raw_payload(&attacker, [4u8; 32], "00000000-0000-4000-8000-000000000014");
        forged.issuer_key_sec1 = root.root_public_sec1();
        let cert = attacker.sign_raw_for_tests(&forged);
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::BadSignature)
        );
    }

    #[test]
    fn wrong_issuer_claim_on_root_signed_cert_is_rejected() {
        // The walk-runs proof (falsifiable): a cert VALIDLY signed by the
        // pinned root whose issuer claim names a different key would pass iff
        // the verifier ignored the field — rejection proves the resolution
        // step executes and gates.
        let root = MeshRoot::generate();
        let other = MeshRoot::generate();
        let mut wrong = valid_raw_payload(&root, [5u8; 32], "00000000-0000-4000-8000-000000000015");
        wrong.issuer_key_sec1 = other.root_public_sec1();
        let cert = root.sign_raw_for_tests(&wrong);
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::UnknownIssuer)
        );
    }

    #[test]
    fn malformed_root_key_and_signature_are_distinguished() {
        let root = MeshRoot::generate();
        let cert = mint_for(&root, [4u8; 32], "00000000-0000-4000-8000-000000000014");
        assert_eq!(
            verify_cert(&cert, b"not-a-sec1-key", NOW, POLICY),
            Err(CertError::BadRootKey)
        );
        let mut bad_sig = cert.clone();
        bad_sig.root_sig = vec![0u8; 3];
        assert_eq!(
            verify_cert(&bad_sig, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::BadSignatureEncoding)
        );
    }

    #[test]
    fn unknown_format_version_and_key_kind_are_rejected() {
        // A well-behaved root never emits these; a validator must still refuse
        // them rather than silent-ignore (ADR 0011 decision 4).
        let root = MeshRoot::generate();
        let mut future_version =
            valid_raw_payload(&root, [5u8; 32], "00000000-0000-4000-8000-000000000015");
        future_version.format_version = FORMAT_VERSION + 1;
        let cert = root.sign_raw_for_tests(&future_version);
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::UnsupportedFormatVersion)
        );

        let mut alien_kind =
            valid_raw_payload(&root, [6u8; 32], "00000000-0000-4000-8000-000000000016");
        alien_kind.transport_key_kind = TRANSPORT_KEY_ED25519_IROH + 1;
        let cert = root.sign_raw_for_tests(&alien_kind);
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::UnsupportedTransportKeyKind)
        );
    }

    #[test]
    fn chain_depth_other_than_one_is_rejected() {
        // v1 defines no intermediates: a deeper (or zero) chain fails closed —
        // the designed old-verifier behavior for future chain shapes.
        let root = MeshRoot::generate();
        for depth in [0u32, 2, 7] {
            let mut deep =
                valid_raw_payload(&root, [7u8; 32], "00000000-0000-4000-8000-000000000017");
            deep.chain_depth = depth;
            let cert = root.sign_raw_for_tests(&deep);
            assert_eq!(
                verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
                Err(CertError::UnsupportedChainDepth),
                "chain_depth {depth} must be rejected"
            );
        }
    }

    #[test]
    fn dev_software_is_rejected_under_production_policy() {
        // The provenance × policy matrix lives in tests/format_freeze_table.rs;
        // this is the load-bearing arm for everything the software root mints.
        let root = MeshRoot::generate();
        let cert = mint_for(&root, [8u8; 32], "00000000-0000-4000-8000-000000000018");
        assert!(
            verify_cert(
                &cert,
                &root.root_public_sec1(),
                NOW,
                VerifierPolicy::AllowDevSoftware
            )
            .is_ok()
        );
        assert_eq!(
            verify_cert(
                &cert,
                &root.root_public_sec1(),
                NOW,
                VerifierPolicy::Production
            ),
            Err(CertError::DevSoftwareRejected)
        );
    }

    #[test]
    fn remaining_life_ceiling_is_the_last_check() {
        // A permanent fault is named over the clock-dependent one, so a
        // ceiling refusal means every other check passed — what the seat's
        // same-bytes heal relies on.
        let root = MeshRoot::generate();
        let mut p = valid_raw_payload(&root, [22u8; 32], "00000000-0000-4000-8000-000000000022");
        p.not_before_unix = 0;
        p.not_after_unix = NOW + 10 * MEMBER_CERT_MAX_REMAINING_LIFE_SECS;
        p.capability_pubkey = IDENTITY_POINT.to_vec();
        let cert = root.sign_raw_for_tests(&p);
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::WeakCapabilityKey)
        );
        p.capability_pubkey = vec![];
        let cert = root.sign_raw_for_tests(&p);
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::RemainingLifeExceedsCeiling {
                not_after_unix: p.not_after_unix,
                now_unix: NOW,
            })
        );
    }

    #[test]
    fn strongbox_provenance_is_accepted_under_both_policies() {
        // Provenance arm 1's STRONGBOX half otherwise lives only in the
        // freeze table's matrix; this keeps a kind(lib)-scoped sweep honest.
        let root = MeshRoot::generate();
        let mut hw = valid_raw_payload(&root, [21u8; 32], "00000000-0000-4000-8000-000000000021");
        hw.key_provenance = KEY_PROVENANCE_STRONGBOX;
        let cert = root.sign_raw_for_tests(&hw);
        for policy in [VerifierPolicy::Production, VerifierPolicy::AllowDevSoftware] {
            verify_cert(&cert, &root.root_public_sec1(), NOW, policy)
                .expect("hardware provenance admits under both policies");
        }
    }

    #[test]
    fn scalar_rule_spot_cases_cover_each_refusal_family() {
        // The exhaustive UCD pin lives in tests/format_freeze_table.rs; these
        // spot cases keep a kind(lib)-scoped sweep from reading the scalar
        // rule as uncovered.
        assert!(grant_v1_string_has_allowed_scalars("plain ASCII text"));
        assert!(!grant_v1_string_has_allowed_scalars("bell\u{0007}"));
        assert!(!grant_v1_string_has_allowed_scalars("sep\u{2028}"));
        assert!(!grant_v1_string_has_allowed_scalars("zw\u{200B}"));
    }

    #[test]
    fn legacy_cert_without_provenance_and_issuer_is_rejected() {
        // A pre-byzantion/1.2 cert lacks tags 12/13: prost decodes 0/empty.
        // The empty issuer claim fails resolution — fail closed; re-mint,
        // never convert.
        let root = MeshRoot::generate();
        let mut legacy =
            valid_raw_payload(&root, [9u8; 32], "00000000-0000-4000-8000-000000000019");
        legacy.key_provenance = 0;
        legacy.issuer_key_sec1 = vec![];
        let cert = root.sign_raw_for_tests(&legacy);
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::UnknownIssuer)
        );

        // With only the issuer present (tag 13 but no tag 12), the zero
        // provenance is outside the closed enum — rejected under BOTH
        // policies.
        let mut no_provenance =
            valid_raw_payload(&root, [9u8; 32], "00000000-0000-4000-8000-000000000019");
        no_provenance.key_provenance = 0;
        let cert = root.sign_raw_for_tests(&no_provenance);
        for policy in [VerifierPolicy::Production, VerifierPolicy::AllowDevSoftware] {
            assert_eq!(
                verify_cert(&cert, &root.root_public_sec1(), NOW, policy),
                Err(CertError::UnknownKeyProvenance)
            );
        }
    }

    #[test]
    fn unified_key_slots_are_rejected_at_mint_and_verify() {
        // ADR 0015 decision 4: capability_pubkey == endpoint_id is forbidden.
        let root = MeshRoot::generate();
        let id = [5u8; 32];
        let mut unified = payload_for(id, "00000000-0000-4000-8000-000000000015");
        unified.capability_pubkey = id.to_vec();
        // Mint refuses at the source…
        assert_eq!(root.mint(unified), Err(CertError::UnifiedKeySlots));
        // …and a validator refuses even a root-signed unified cert.
        let mut unified_raw = valid_raw_payload(&root, id, "00000000-0000-4000-8000-000000000015");
        unified_raw.capability_pubkey = id.to_vec();
        let cert = root.sign_raw_for_tests(&unified_raw);
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::UnifiedKeySlots)
        );
        // A distinct (or absent) capability key passes.
        let mut distinct = payload_for(id, "00000000-0000-4000-8000-000000000015");
        distinct.capability_pubkey = capability_pub(6);
        let cert = root.mint(distinct).unwrap();
        assert!(verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY).is_ok());
    }

    #[test]
    fn weak_capability_pubkey_is_refused_at_mint_and_verify() {
        // A low-order slot admits a signature forgery needing no private key;
        // a mixed-order one collides with an honest member's signatures. The
        // slot is validated structurally, at BOTH gates, so a root-signed
        // payload that never passed a mint guard still fails.
        let root = MeshRoot::generate();
        let id = [5u8; 32];
        let uuid = "00000000-0000-4000-8000-000000000016";

        for (name, slot) in weak_capability_slots() {
            let mut p = payload_for(id, uuid);
            p.capability_pubkey = slot.clone();
            assert_eq!(
                root.mint(p),
                Err(CertError::WeakCapabilityKey),
                "mint must refuse slot {name:?}"
            );

            let mut raw = valid_raw_payload(&root, id, uuid);
            raw.capability_pubkey = slot;
            let cert = root.sign_raw_for_tests(&raw);
            assert_eq!(
                verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
                Err(CertError::WeakCapabilityKey),
                "verify must refuse root-signed slot {name:?}"
            );
        }
    }

    /// Install a REAL seat's snapshot under this verifier and report what the
    /// weak-key rule makes of every live capability slot.
    ///
    /// The hardening is only safe because honestly generated keys are `[s]B`
    /// and therefore always prime-order — but that is an argument, and an
    /// argument is not evidence about a fleet that already exists. This is the
    /// evidence. Point it at a seat's state dir:
    ///
    /// ```text
    /// PROXENOS_LIVE_SNAPSHOT_DIR=~/.proxenos/selfhost/state/mesh \
    ///   cargo test -p proxenos-mesh-cert --lib live_snapshot -- --ignored --nocapture
    /// ```
    ///
    /// Self-skips when the variable is unset, so it never gates CI.
    #[test]
    #[ignore = "reads a live seat's installed snapshot; set PROXENOS_LIVE_SNAPSHOT_DIR"]
    fn the_live_snapshot_still_installs_under_the_weak_key_rule() {
        let Ok(dir) = std::env::var("PROXENOS_LIVE_SNAPSHOT_DIR") else {
            eprintln!("PROXENOS_LIVE_SNAPSHOT_DIR unset — skipping");
            return;
        };
        let dir = std::path::Path::new(&dir);
        let snapshot = SignedSnapshot::decode(
            std::fs::read(dir.join("snapshot.bin"))
                .expect("snapshot.bin")
                .as_slice(),
        )
        .expect("decode");
        let root = std::fs::read(dir.join("root-pub.sec1")).expect("root-pub.sec1");
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_secs();

        let set = AuthorizedSet::from_snapshot(&snapshot, &root, now, VerifierPolicy::Production)
            .expect("the live snapshot must still install under the hardened verifier");
        eprintln!("epoch {} — {} members", set.epoch(), set.len());

        let mut refused = vec![];
        for id in set.member_ids().copied().collect::<Vec<_>>() {
            let uuid = set.device_uuid_of(&id).expect("member").to_string();
            let slot = &set.member(&uuid).expect("member").capability_pubkey;
            let verdict = if slot.is_empty() {
                "no capability key".to_string()
            } else if is_valid_capability_pubkey(slot) {
                format!("prime-order OK ({} bytes)", slot.len())
            } else {
                refused.push(uuid.clone());
                format!("WOULD BE REFUSED ({} bytes)", slot.len())
            };
            eprintln!("  {uuid}  {verdict}");
        }
        assert!(
            refused.is_empty(),
            "live members whose capability slot the rule would refuse: {refused:?}"
        );
    }

    #[test]
    fn weak_capability_pubkey_never_reaches_a_set() {
        // The first line, end to end: a root-signed cert carrying a low-order
        // slot DROPS at set-build (fail-closed — the member is simply absent),
        // rather than refusing the whole snapshot and making one bad cert a
        // fleet-wide authorization-DoS lever. Its honest peer still admits.
        let root = MeshRoot::generate();
        let good = mint_for(&root, [1u8; 32], "00000000-0000-4000-8000-0000000000da");
        let mut raw = valid_raw_payload(&root, [2u8; 32], "00000000-0000-4000-8000-0000000000db");
        raw.capability_pubkey = IDENTITY_POINT.to_vec();
        let poisoned = root.sign_raw_for_tests(&raw);
        let snap = root
            .sign_snapshot(1, &[good, poisoned], &[])
            .expect("sign snapshot");

        let set =
            AuthorizedSet::from_snapshot(&snap, &root.root_public_sec1(), NOW, POLICY).unwrap();
        assert!(set.member("00000000-0000-4000-8000-0000000000da").is_some());
        assert!(set.member("00000000-0000-4000-8000-0000000000db").is_none());
    }

    #[test]
    fn malformed_endpoint_id_is_refused_at_verify_by_name() {
        // Previously deferred to `to_id32` at set-build, where the cert
        // vanished without a named reason.
        let root = MeshRoot::generate();
        let uuid = "00000000-0000-4000-8000-000000000017";
        for len in [0usize, 31, 33] {
            let mut raw = valid_raw_payload(&root, [5u8; 32], uuid);
            raw.endpoint_id = vec![0xEE; len];
            let cert = root.sign_raw_for_tests(&raw);
            assert_eq!(
                verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
                Err(CertError::MalformedEndpointId),
                "endpoint_id of {len} bytes"
            );
        }
    }

    #[test]
    fn snapshot_roundtrip_provisions_and_revokes_by_device() {
        let root = MeshRoot::generate();
        let a = [10u8; 32];
        let b = [11u8; 32];
        let members = [
            (a, "00000000-0000-4000-8000-0000000000aa"),
            (b, "00000000-0000-4000-8000-0000000000ab"),
        ];
        let pk = root.root_public_sec1();

        // Epoch 1: everyone provisioned, no revocation.
        let snap1 = snapshot_for(&root, 1, &members, &[]);
        let set = AuthorizedSet::from_snapshot(&snap1, &pk, NOW, POLICY).unwrap();
        assert_eq!(set.len(), 2);
        assert!(!set.is_empty());
        assert!(set.contains(&a) && set.contains(&b));
        assert_eq!(set.epoch(), 1);

        // Epoch 2: device-b revoked — its endpoint leaves the set atomically
        // with the epoch advance.
        let snap2 = snapshot_for(
            &root,
            2,
            &members,
            &["00000000-0000-4000-8000-0000000000ab"],
        );
        let set2 = AuthorizedSet::from_snapshot(&snap2, &pk, NOW, POLICY).unwrap();
        assert!(set2.contains(&a) && !set2.contains(&b));
        assert_eq!(set2.epoch(), 2);

        // The inner revocation's doc-deprecated seq is stamped = epoch.
        let payload = SnapshotPayload::decode(snap2.payload.as_slice()).unwrap();
        let rev = verify_revocation(payload.revocation.as_ref().unwrap(), &pk).unwrap();
        assert_eq!(rev.seq, 2);
        // No revocation ever happened at epoch 1: the field is absent.
        let payload1 = SnapshotPayload::decode(snap1.payload.as_slice()).unwrap();
        assert!(payload1.revocation.is_none());
    }

    #[test]
    fn epoch_monotonicity_is_caller_owned() {
        // Retiring a cert = omitting it from the next snapshot (freeze item ②
        // declined); resurrection-by-replay is blocked by the CALLER's
        // install-iff-greater check, demonstrated here.
        let root = MeshRoot::generate();
        let old_key = [12u8; 32];
        let new_key = [13u8; 32];
        let pk = root.root_public_sec1();

        let snap1 = snapshot_for(
            &root,
            1,
            &[(old_key, "00000000-0000-4000-8000-0000000000ac")],
            &[],
        );
        let snap2 = snapshot_for(
            &root,
            2,
            &[(new_key, "00000000-0000-4000-8000-0000000000ac")],
            &[],
        );

        let mut installed = AuthorizedSet::from_snapshot(&snap1, &pk, NOW, POLICY).unwrap();
        let candidate = AuthorizedSet::from_snapshot(&snap2, &pk, NOW, POLICY).unwrap();
        // Epoch 2 supersedes: the rotated-out key is gone at install.
        assert!(candidate.epoch() > installed.epoch());
        installed = candidate;
        assert!(installed.contains(&new_key) && !installed.contains(&old_key));

        // Replaying the (validly signed) old snapshot yields a LOWER epoch —
        // the caller refuses to install it.
        let replay = AuthorizedSet::from_snapshot(&snap1, &pk, NOW, POLICY).unwrap();
        assert!(
            replay.epoch() <= installed.epoch(),
            "replay must not supersede"
        );
    }

    #[test]
    fn a_set_carries_the_hashes_of_its_root_and_of_the_signed_list() {
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();
        let member = [([12u8; 32], "00000000-0000-4000-8000-0000000000ac")];
        let list = snapshot_for(&root, 1, &member, &[]);
        let set = AuthorizedSet::from_snapshot(&list, &pk, NOW, POLICY).unwrap();
        let hashes = SnapshotHashes {
            root: Sha256::digest(&pk).into(),
            payload: Sha256::digest(&list.payload).into(),
        };
        assert_eq!(set.hashes(), Some(hashes));
        assert_eq!(AuthorizedSet::default().hashes(), None);
    }

    #[test]
    fn device_revocation_covers_every_cert_for_that_device() {
        // The 0011 point of device-scoped revocation: a rotated (re-keyed)
        // cert for the same device is dead too — no per-EndpointId
        // enumeration by the root.
        let root = MeshRoot::generate();
        let old_key = [12u8; 32];
        let new_key = [13u8; 32];
        let members = [
            (old_key, "00000000-0000-4000-8000-0000000000ac"),
            (new_key, "00000000-0000-4000-8000-0000000000ac"),
        ];
        let snap = snapshot_for(
            &root,
            1,
            &members,
            &["00000000-0000-4000-8000-0000000000ac"],
        );
        let set =
            AuthorizedSet::from_snapshot(&snap, &root.root_public_sec1(), NOW, POLICY).unwrap();
        assert!(set.is_empty());
    }

    #[test]
    fn invalid_and_foreign_certs_inside_a_valid_snapshot_drop_silently() {
        let root = MeshRoot::generate();
        let foreign = MeshRoot::generate();
        let good = [20u8; 32];
        let bad = [21u8; 32];
        let mut tampered = mint_for(&root, [22u8; 32], "00000000-0000-4000-8000-0000000000a1");
        tampered.payload[0] ^= 0xff;
        let certs = vec![
            mint_for(&root, good, "00000000-0000-4000-8000-0000000000a2"),
            mint_for(&foreign, bad, "00000000-0000-4000-8000-0000000000a3"), // chains to the wrong root
            tampered,
        ];
        let snap = root.sign_snapshot(1, &certs, &[]).expect("sign snapshot");
        let set =
            AuthorizedSet::from_snapshot(&snap, &root.root_public_sec1(), NOW, POLICY).unwrap();
        assert_eq!(set.len(), 1);
        assert!(set.contains(&good));
        assert!(!set.contains(&bad));
    }

    #[test]
    fn snapshot_outer_tamper_is_a_hard_err() {
        // A tampered snapshot must never verify into a (silently empty or
        // altered) set — the consumer keeps its installed one.
        let root = MeshRoot::generate();
        let snap = snapshot_for(
            &root,
            3,
            &[([30u8; 32], "00000000-0000-4000-8000-0000000000aa")],
            &[],
        );
        let pk = root.root_public_sec1();

        let mut payload_tamper = snap.clone();
        let idx = payload_tamper.payload.len() / 2;
        payload_tamper.payload[idx] ^= 0xff;
        assert!(AuthorizedSet::from_snapshot(&payload_tamper, &pk, NOW, POLICY).is_err());

        let mut sig_tamper = snap;
        sig_tamper.root_sig[0] ^= 0xff;
        assert!(AuthorizedSet::from_snapshot(&sig_tamper, &pk, NOW, POLICY).is_err());
    }

    #[test]
    fn foreign_or_mismatched_snapshot_authority_is_a_hard_err() {
        let root = MeshRoot::generate();
        let foreign = MeshRoot::generate();
        let cert = mint_for(&root, [31u8; 32], "00000000-0000-4000-8000-0000000000aa");

        // A snapshot signed by (and claiming) a foreign authority.
        let foreign_snap = foreign
            .sign_snapshot(1, std::slice::from_ref(&cert), &[])
            .expect("sign snapshot");
        assert_eq!(
            AuthorizedSet::from_snapshot(&foreign_snap, &root.root_public_sec1(), NOW, POLICY)
                .err(),
            Some(CertError::SnapshotAuthorityMismatch)
        );

        // The claim is never a key source: a snapshot CLAIMING our pinned
        // authority but signed by a foreign key resolves, then fails the
        // signature check under the pinned key.
        let forged_payload = SnapshotPayload {
            format_version: SNAPSHOT_FORMAT_VERSION,
            epoch: 1,
            authority_key_sec1: root.root_public_sec1(),
            certs: vec![cert],
            revocation: None,
            relays: vec![],
        };
        let forged = foreign.sign_snapshot_raw_for_tests(&forged_payload);
        assert_eq!(
            AuthorizedSet::from_snapshot(&forged, &root.root_public_sec1(), NOW, POLICY).err(),
            Some(CertError::BadSignature)
        );
    }

    #[test]
    fn unknown_snapshot_format_version_is_a_hard_err() {
        let root = MeshRoot::generate();
        let alien = SnapshotPayload {
            format_version: SNAPSHOT_FORMAT_VERSION + 1,
            epoch: 1,
            authority_key_sec1: root.root_public_sec1(),
            certs: vec![mint_for(
                &root,
                [32u8; 32],
                "00000000-0000-4000-8000-0000000000aa",
            )],
            revocation: None,
            relays: vec![],
        };
        let snap = root.sign_snapshot_raw_for_tests(&alien);
        assert_eq!(
            AuthorizedSet::from_snapshot(&snap, &root.root_public_sec1(), NOW, POLICY).err(),
            Some(CertError::UnsupportedSnapshotFormatVersion)
        );
    }

    #[test]
    fn invalid_inner_revocation_is_a_hard_err() {
        // Silently dropping an unverifiable revocation list would resurrect
        // revoked devices while keeping the certs — the mix-and-match hole
        // the signed snapshot closes. An honest authority can never produce
        // this state (the outer signature covers the inner list), so it
        // always indicates malfunction or cross-key mixing: fail closed.
        let root = MeshRoot::generate();
        let foreign = MeshRoot::generate();
        let cert = mint_for(&root, [33u8; 32], "00000000-0000-4000-8000-0000000000aa");
        // Build a foreign-signed revocation list naming device-a…
        let foreign_snap = foreign
            .sign_snapshot(1, &[], &["00000000-0000-4000-8000-0000000000aa"])
            .expect("sign snapshot");
        let foreign_payload = SnapshotPayload::decode(foreign_snap.payload.as_slice()).unwrap();
        // …and embed it in an otherwise-valid snapshot signed by OUR root.
        let mixed = SnapshotPayload {
            format_version: SNAPSHOT_FORMAT_VERSION,
            epoch: 2,
            authority_key_sec1: root.root_public_sec1(),
            certs: vec![cert],
            revocation: foreign_payload.revocation,
            relays: vec![],
        };
        let snap = root.sign_snapshot_raw_for_tests(&mixed);
        assert_eq!(
            AuthorizedSet::from_snapshot(&snap, &root.root_public_sec1(), NOW, POLICY).err(),
            Some(CertError::BadSignature)
        );
    }

    // =========================================================================
    // The external-signer mint API (byzantion/1.5): the same stamping
    // discipline as mint/sign_snapshot, signature factored out. The
    // format-identity and Production-admission arms live in
    // tests/format_freeze_table.rs (+ the proptest sibling).
    // =========================================================================

    /// A fixed software signer standing in for the platform secure element —
    /// shared between a [`MeshRoot`] and direct p256 signing so the parity
    /// checks are byte-exact end-to-end (RFC 6979 determinism).
    fn fixed_signing_key() -> SigningKey {
        SigningKey::from_slice(&[0x42u8; 32]).unwrap()
    }

    #[test]
    fn external_builder_stamps_like_mint_with_external_custody() {
        let root = MeshRoot::generate();
        let issuer = root.root_public_sec1();
        // Caller-supplied stamped fields must be overwritten — in particular
        // the external path cannot be talked INTO dev_software (the mirror of
        // mint's cannot-be-talked-into-SE test).
        let mut p = payload_for([7u8; 32], "00000000-0000-4000-8000-000000000001");
        p.format_version = 99;
        p.transport_key_kind = 7;
        p.key_provenance = KEY_PROVENANCE_DEV_SOFTWARE;
        p.issuer_key_sec1 = vec![0xde, 0xad];
        let bytes =
            external_cert_signing_bytes(p, ExternalKeyCustody::SecureEnclave, &issuer).unwrap();
        // The signing bytes are the LABELED message; the payload follows.
        let payload = bytes.strip_prefix(CERT_DOMAIN_LABEL_V3).unwrap();
        let decoded = CertPayload::decode(payload).unwrap();
        assert_eq!(decoded.format_version, FORMAT_VERSION);
        assert_eq!(decoded.transport_key_kind, TRANSPORT_KEY_ED25519_IROH);
        assert_eq!(decoded.key_provenance, KEY_PROVENANCE_SE);
        assert_eq!(decoded.issuer_key_sec1, issuer);
    }

    #[test]
    fn external_custody_enum_is_closed_over_exactly_the_two_hardware_tokens() {
        let root = MeshRoot::generate();
        let issuer = root.root_public_sec1();
        // No wildcard arm: adding a variant fails compilation here, forcing
        // the wire mapping (and the verifier matrix) to be revisited.
        for custody in [
            ExternalKeyCustody::SecureEnclave,
            ExternalKeyCustody::StrongBox,
        ] {
            let expected = match custody {
                ExternalKeyCustody::SecureEnclave => KEY_PROVENANCE_SE,
                ExternalKeyCustody::StrongBox => KEY_PROVENANCE_STRONGBOX,
            };
            let bytes = external_cert_signing_bytes(
                payload_for([9u8; 32], "00000000-0000-4000-8000-000000000019"),
                custody,
                &issuer,
            )
            .unwrap();
            let decoded =
                CertPayload::decode(bytes.strip_prefix(CERT_DOMAIN_LABEL_V3).unwrap()).unwrap();
            assert_eq!(decoded.key_provenance, expected);
        }
    }

    #[test]
    fn external_builders_refuse_unified_slots_and_garbage_keys() {
        let root = MeshRoot::generate();
        let id = [5u8; 32];
        // mint's unified-slot guard, verbatim, at the external source.
        let mut unified = payload_for(id, "00000000-0000-4000-8000-000000000015");
        unified.capability_pubkey = id.to_vec();
        assert_eq!(
            external_cert_signing_bytes(
                unified,
                ExternalKeyCustody::SecureEnclave,
                &root.root_public_sec1()
            ),
            Err(CertError::UnifiedKeySlots)
        );
        // Fail fast on an issuer/authority key that can never verify.
        assert_eq!(
            external_cert_signing_bytes(
                payload_for(id, "00000000-0000-4000-8000-000000000015"),
                ExternalKeyCustody::SecureEnclave,
                b"not-a-sec1-key"
            ),
            Err(CertError::BadRootKey)
        );
        assert_eq!(
            external_snapshot_signing_bytes(1, &[], None, &[], b"not-a-sec1-key"),
            Err(CertError::BadRootKey)
        );
        // The weak-slot gate in its refusing direction at the external
        // source — it otherwise dies only through the accepting-direction
        // golden vectors.
        for (case, weak) in weak_capability_slots() {
            let mut p = payload_for(id, "00000000-0000-4000-8000-000000000015");
            p.capability_pubkey = weak;
            assert_eq!(
                external_cert_signing_bytes(
                    p,
                    ExternalKeyCustody::SecureEnclave,
                    &root.root_public_sec1()
                ),
                Err(CertError::WeakCapabilityKey),
                "{case}"
            );
        }
    }

    #[test]
    fn externally_signed_cert_verifies_under_production() {
        let signer = fixed_signing_key();
        let issuer = signer.verifying_key().to_sec1_bytes().to_vec();
        let bytes = external_cert_signing_bytes(
            payload_for([8u8; 32], "00000000-0000-4000-8000-000000000018"),
            ExternalKeyCustody::SecureEnclave,
            &issuer,
        )
        .unwrap();
        let sig: Signature = signer.sign(&bytes);
        let cert = assemble_cert_from_signing_bytes(bytes, sig.to_bytes().to_vec()).unwrap();
        let payload = verify_cert(&cert, &issuer, NOW, VerifierPolicy::Production).unwrap();
        assert_eq!(payload.key_provenance, KEY_PROVENANCE_SE);
    }

    #[test]
    fn external_snapshot_builder_is_byte_exact_with_sign_snapshot() {
        // One key drives both paths: sign_snapshot internally, and the
        // external build-sign-assemble sequence with direct p256 signing.
        // RFC 6979 makes equality byte-exact end-to-end, signature included.
        let signing = fixed_signing_key();
        let root = MeshRoot {
            signing: signing.clone(),
        };
        let certs = vec![
            mint_for(&root, [1u8; 32], "00000000-0000-4000-8000-0000000000aa"),
            mint_for(&root, [2u8; 32], "00000000-0000-4000-8000-0000000000ab"),
        ];

        // No-revocation arm (the byzantion/1.5 provision shape).
        let via_root = root.sign_snapshot(1, &certs, &[]).expect("sign snapshot");
        let signing_bytes =
            external_snapshot_signing_bytes(1, &certs, None, &[], &root.root_public_sec1())
                .unwrap();
        assert_eq!(
            signing_bytes,
            labeled(SNAPSHOT_DOMAIN_LABEL_V3, &via_root.payload),
            "the external signing bytes must be exactly the labeled internal payload"
        );
        let sig: Signature = signing.sign(&signing_bytes);
        assert_eq!(
            assemble_snapshot_from_signing_bytes(signing_bytes, sig.to_bytes().to_vec()).unwrap(),
            via_root
        );

        // Revocation arm: the external builder embeds a PRE-SIGNED inner
        // list (extracted from sign_snapshot's output — there is no external
        // revocation builder, by decision).
        let via_root2 = root
            .sign_snapshot(2, &certs, &["00000000-0000-4000-8000-0000000000ab"])
            .expect("sign snapshot");
        let decoded = SnapshotPayload::decode(via_root2.payload.as_slice()).unwrap();
        let sb2 = external_snapshot_signing_bytes(
            2,
            &certs,
            decoded.revocation,
            &[],
            &root.root_public_sec1(),
        )
        .unwrap();
        assert_eq!(sb2, labeled(SNAPSHOT_DOMAIN_LABEL_V3, &via_root2.payload));
        let sig2: Signature = signing.sign(&sb2);
        assert_eq!(
            assemble_snapshot_from_signing_bytes(sb2, sig2.to_bytes().to_vec()).unwrap(),
            via_root2
        );

        // Relay arm: the external builder and sign_snapshot_with_relays are
        // byte-exact over the same relay set too.
        let relays = [fsn1_relay_entry()];
        let via_root3 = root
            .sign_snapshot_with_relays(3, &certs, &[], &relays)
            .unwrap();
        let sb3 =
            external_snapshot_signing_bytes(3, &certs, None, &relays, &root.root_public_sec1())
                .unwrap();
        assert_eq!(sb3, labeled(SNAPSHOT_DOMAIN_LABEL_V3, &via_root3.payload));
    }

    // =========================================================================
    // byzantion/5.1: domain separation + the relay ceiling.
    // =========================================================================

    /// The fsn1-shaped relay entry (the standing region) — roles deliberately
    /// 0 so the force-stamp is what the assertions observe.
    fn fsn1_relay_entry() -> RelayEntry {
        RelayEntry {
            name: "fsn1".to_string(),
            url: "https://fsn1.relay.proxenos.systems".to_string(),
            roles: 0,
            region: "eu-fsn1".to_string(),
        }
    }

    #[test]
    fn relay_ceiling_roundtrips_and_roles_are_force_stamped() {
        let root = MeshRoot::generate();
        let cert = mint_for(&root, [40u8; 32], "00000000-0000-4000-8000-0000000000aa");
        let snap = root
            .sign_snapshot_with_relays(1, std::slice::from_ref(&cert), &[], &[fsn1_relay_entry()])
            .unwrap();
        let set =
            AuthorizedSet::from_snapshot(&snap, &root.root_public_sec1(), NOW, POLICY).unwrap();
        assert_eq!(set.relays().len(), 1);
        let entry = &set.relays()[0];
        assert_eq!(entry.name, "fsn1");
        assert_eq!(entry.url, "https://fsn1.relay.proxenos.systems");
        assert_eq!(entry.region, "eu-fsn1");
        // The builder — not the caller — granted the role bit.
        assert_eq!(entry.roles, RELAY_ROLE_RELAY);

        // The empty set (sign_snapshot's shape) is the signed LAN-only
        // posture and roundtrips as exactly that.
        let lan_only = root
            .sign_snapshot(2, std::slice::from_ref(&cert), &[])
            .expect("sign snapshot");
        let set2 =
            AuthorizedSet::from_snapshot(&lan_only, &root.root_public_sec1(), NOW, POLICY).unwrap();
        assert!(set2.relays().is_empty());
        assert!(AuthorizedSet::default().relays().is_empty());
    }

    #[test]
    fn relay_mint_validation_refuses_malformed_entries() {
        let root = MeshRoot::generate();
        let entry = |name: &str, url: &str| RelayEntry {
            name: name.to_string(),
            url: url.to_string(),
            roles: 0,
            region: String::new(),
        };
        let bad_sets: &[(&str, Vec<RelayEntry>)] = &[
            ("empty name", vec![entry("", "https://r.example.com")]),
            ("http scheme", vec![entry("r", "http://r.example.com")]),
            ("unparseable", vec![entry("r", "not a url")]),
            ("trailing dot", vec![entry("r", "https://r.example.com.")]),
            ("userinfo", vec![entry("r", "https://user@r.example.com")]),
            // The username-only case above kills just one side of the
            // userinfo disjunction; password-only isolates the other.
            (
                "password-only userinfo",
                vec![entry("r", "https://:pw@r.example.com")],
            ),
            ("query", vec![entry("r", "https://r.example.com/?x=1")]),
            ("fragment", vec![entry("r", "https://r.example.com/#frag")]),
            (
                "duplicate name",
                vec![
                    entry("r", "https://a.example.com"),
                    entry("r", "https://b.example.com"),
                ],
            ),
            (
                // url::Url normalizes the empty path — parsed equality catches
                // what raw string compare would miss. Both spellings pass the
                // input rule, so the uniqueness check is what refuses (an
                // uppercase host here would be refused by the spelling rule
                // first and test nothing about uniqueness).
                "duplicate URL after parse",
                vec![
                    entry("a", "https://r.example.com"),
                    entry("b", "https://r.example.com/"),
                ],
            ),
        ];
        for (case, relays) in bad_sets {
            let got = root
                .sign_snapshot_with_relays(1, &[], &[], relays)
                .map(|_| ());
            // The external builder enforces the SAME rules at the source.
            let got_ext =
                external_snapshot_signing_bytes(1, &[], None, relays, &root.root_public_sec1())
                    .map(|_| ());
            for (builder, got) in [("internal", got), ("external", got_ext)] {
                let Err(CertError::InvalidRelayEntry(msg)) = &got else {
                    panic!("{case} ({builder}): expected InvalidRelayEntry, got {got:?}")
                };
                // A uniqueness case must be refused BY the uniqueness check,
                // by position: were the input rule to refuse one of its
                // entries first, the check could be broken and stay green.
                let want = match *case {
                    "duplicate name" => Some("relay entry 2: name repeats relay entry 1"),
                    "duplicate URL after parse" => {
                        Some("relay entry 2: url repeats relay entry 1 after parse")
                    }
                    _ => None,
                };
                if let Some(want) = want {
                    assert_eq!(msg, want, "{case} ({builder})");
                }
            }
        }
    }

    #[test]
    fn verify_side_relay_drop_rules_shrink_never_error() {
        // Inside a VALIDLY-SIGNED snapshot, individually-bad relay entries
        // drop (ceiling-shrink is the fail-closed direction for a grant) —
        // never a hard error, and never admission.
        let root = MeshRoot::generate();
        let cert = mint_for(&root, [41u8; 32], "00000000-0000-4000-8000-0000000000aa");
        let good = RelayEntry {
            roles: RELAY_ROLE_RELAY,
            ..fsn1_relay_entry()
        };
        let payload = SnapshotPayload {
            format_version: SNAPSHOT_FORMAT_VERSION,
            epoch: 1,
            authority_key_sec1: root.root_public_sec1(),
            certs: vec![cert],
            revocation: None,
            relays: vec![
                good.clone(),
                // No known role bit (proto3 default 0 grants nothing).
                RelayEntry {
                    name: "no-bit".to_string(),
                    url: "https://no-bit.example.com".to_string(),
                    roles: 0,
                    region: String::new(),
                },
                // An unknown FUTURE bit alone contributes nothing either
                // (per-bit ignore-unknown; bit 2 is the reserved coord bit).
                RelayEntry {
                    name: "future-bit".to_string(),
                    url: "https://future.example.com".to_string(),
                    roles: 2,
                    region: String::new(),
                },
                // Non-canonical URL.
                RelayEntry {
                    name: "bad-url".to_string(),
                    url: "http://plain.example.com".to_string(),
                    roles: RELAY_ROLE_RELAY,
                    region: String::new(),
                },
                // Duplicate name — keep-first, drop-later.
                RelayEntry {
                    name: "fsn1".to_string(),
                    url: "https://impostor.example.com".to_string(),
                    roles: RELAY_ROLE_RELAY,
                    region: String::new(),
                },
            ],
        };
        let snap = root.sign_snapshot_raw_for_tests(&payload);
        let set =
            AuthorizedSet::from_snapshot(&snap, &root.root_public_sec1(), NOW, POLICY).unwrap();
        assert_eq!(set.relays(), &[good]);
        // Membership is untouched by relay-entry trouble.
        assert_eq!(set.len(), 1);

        // A known bit ORed with an unknown one still grants the known role.
        let mixed = SnapshotPayload {
            relays: vec![RelayEntry {
                roles: RELAY_ROLE_RELAY | 4,
                ..fsn1_relay_entry()
            }],
            epoch: 2,
            ..payload
        };
        let snap2 = root.sign_snapshot_raw_for_tests(&mixed);
        let set2 =
            AuthorizedSet::from_snapshot(&snap2, &root.root_public_sec1(), NOW, POLICY).unwrap();
        assert_eq!(set2.relays().len(), 1);
    }

    /// The input rule binds MINT only: an already-signed snapshot whose relay
    /// entries mint now refuses (a look-alike host, an invisible character,
    /// an uppercase host, a name and region outside the grammar) still
    /// verifies with every entry KEPT, exactly as installed. A seat never
    /// starts dropping a relay it accepted the day before.
    #[test]
    fn the_relay_input_rule_never_changes_what_an_already_signed_snapshot_means() {
        let root = MeshRoot::generate();
        let cert = mint_for(&root, [42u8; 32], "00000000-0000-4000-8000-0000000000aa");
        let entry = |name: &str, url: &str, region: &str| RelayEntry {
            name: name.to_string(),
            url: url.to_string(),
            roles: RELAY_ROLE_RELAY,
            region: region.to_string(),
        };
        let relays = vec![
            entry(
                "f\u{455}n1",
                "https://fsn1.relay.pr\u{43e}xenos.systems",
                "eu-fsn1",
            ),
            entry("zwsp", "https://fsn1.relay.prox\u{200b}enos.example", ""),
            entry("UPPER", "https://HEL1.relay.proxenos.systems", "Eu Hel1"),
        ];
        for relay in &relays {
            assert!(
                relay_entry_input_error(&relay.name, &relay.url, &relay.region).is_some(),
                "fixture must be one mint refuses: {relay:?}"
            );
        }
        let payload = SnapshotPayload {
            format_version: SNAPSHOT_FORMAT_VERSION,
            epoch: 1,
            authority_key_sec1: root.root_public_sec1(),
            certs: vec![cert],
            revocation: None,
            relays: relays.clone(),
        };
        let snap = root.sign_snapshot_raw_for_tests(&payload);
        let set =
            AuthorizedSet::from_snapshot(&snap, &root.root_public_sec1(), NOW, POLICY).unwrap();
        assert_eq!(set.relays(), relays.as_slice());
    }

    #[test]
    fn cross_type_label_separation_is_by_construction() {
        // The future/0042 property, now guaranteed rather than emergent: the
        // ONLY difference between these artifacts and valid ones is which
        // label the signature covers — every pre-signature gate passes, so
        // rejection proves the label separation itself.
        let root = MeshRoot::generate();

        // A fully-valid v3 cert payload, signed under the SNAPSHOT label:
        // decode ok, version ok, issuer resolves — the signature check under
        // the CERT label MUST be what refuses it.
        let cert_payload =
            valid_raw_payload(&root, [50u8; 32], "00000000-0000-4000-8000-000000000050");
        let bytes = cert_payload.encode_to_vec();
        let sig: Signature = root
            .signing
            .sign(&labeled(SNAPSHOT_DOMAIN_LABEL_V3, &bytes));
        let cross_cert = DeviceCert {
            payload: bytes,
            root_sig: sig.to_bytes().to_vec(),
        };
        assert_eq!(
            verify_cert(&cross_cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::BadSignature)
        );

        // And the mirror: a fully-valid v3 snapshot payload signed under the
        // CERT label.
        let snap_payload = SnapshotPayload {
            format_version: SNAPSHOT_FORMAT_VERSION,
            epoch: 1,
            authority_key_sec1: root.root_public_sec1(),
            certs: vec![mint_for(
                &root,
                [51u8; 32],
                "00000000-0000-4000-8000-000000000051",
            )],
            revocation: None,
            relays: vec![],
        };
        let bytes = snap_payload.encode_to_vec();
        let sig: Signature = root.signing.sign(&labeled(CERT_DOMAIN_LABEL_V3, &bytes));
        let cross_snap = SignedSnapshot {
            payload: bytes,
            root_sig: sig.to_bytes().to_vec(),
        };
        assert_eq!(
            AuthorizedSet::from_snapshot(&cross_snap, &root.root_public_sec1(), NOW, POLICY).err(),
            Some(CertError::BadSignature)
        );

        // The bare (v1-style, unlabeled) preimage fails the same way — a
        // labeled verifier never accepts an unprefixed artifact (no theater).
        let cert_payload2 =
            valid_raw_payload(&root, [52u8; 32], "00000000-0000-4000-8000-000000000052");
        let bytes2 = cert_payload2.encode_to_vec();
        let bare_sig: Signature = root.signing.sign(&bytes2);
        let bare_cert = DeviceCert {
            payload: bytes2,
            root_sig: bare_sig.to_bytes().to_vec(),
        };
        assert_eq!(
            verify_cert(&bare_cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::BadSignature)
        );
    }

    #[test]
    fn assemble_from_signing_bytes_validates_the_label() {
        let signer = fixed_signing_key();
        let issuer = signer.verifying_key().to_sec1_bytes().to_vec();
        let cert_bytes = external_cert_signing_bytes(
            payload_for([8u8; 32], "00000000-0000-4000-8000-000000000018"),
            ExternalKeyCustody::SecureEnclave,
            &issuer,
        )
        .unwrap();
        let sig: Signature = signer.sign(&cert_bytes);
        let sig64 = sig.to_bytes().to_vec();

        // Cross-typed assembly refuses: cert signing bytes are not snapshot
        // signing bytes.
        assert_eq!(
            assemble_snapshot_from_signing_bytes(cert_bytes.clone(), sig64.clone()).err(),
            Some(CertError::SigningBytesLabelMismatch)
        );
        // Bare payload bytes (a stale v1-era signer) refuse too.
        let bare = cert_bytes[CERT_DOMAIN_LABEL_V3.len()..].to_vec();
        assert_eq!(
            assemble_cert_from_signing_bytes(bare, sig64.clone()).err(),
            Some(CertError::SigningBytesLabelMismatch)
        );
        // The well-formed path strips the label and stores the bare payload.
        let cert = assemble_cert_from_signing_bytes(cert_bytes.clone(), sig64).unwrap();
        assert_eq!(
            cert.payload.as_slice(),
            &cert_bytes[CERT_DOMAIN_LABEL_V3.len()..]
        );
    }

    #[test]
    fn superseded_format_versions_are_refused_by_name() {
        // The strict-v3 contract at the unit level (the committed v1 and v2
        // golden vectors are the integration-level twins in
        // format_freeze_table.rs): versions 1 and 2 refuse NAMING THE VERSION
        // ERROR, not BadSignature — the version gate runs before the
        // signature check.
        let root = MeshRoot::generate();
        for superseded in [1u32, 2] {
            let mut old =
                valid_raw_payload(&root, [53u8; 32], "00000000-0000-4000-8000-000000000053");
            old.format_version = superseded;
            let cert = root.sign_raw_for_tests(&old);
            assert_eq!(
                verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
                Err(CertError::UnsupportedFormatVersion),
                "cert v{superseded} must refuse by name"
            );

            let snap_payload = SnapshotPayload {
                format_version: superseded,
                epoch: 1,
                authority_key_sec1: root.root_public_sec1(),
                certs: vec![],
                revocation: None,
                relays: vec![],
            };
            let snap = root.sign_snapshot_raw_for_tests(&snap_payload);
            assert_eq!(
                AuthorizedSet::from_snapshot(&snap, &root.root_public_sec1(), NOW, POLICY).err(),
                Some(CertError::UnsupportedSnapshotFormatVersion),
                "snapshot v{superseded} must refuse by name"
            );
        }
    }

    // ---- format v3: the canonical device-UUID grammar (ADR 0030) ----

    #[test]
    fn the_uuid_grammar_is_shape_only_and_byte_exact() {
        // Accepted: canonical 36-byte lowercase-hyphenated, any version
        // nibble (allocation policy is not a format property).
        for ok in [
            "00000000-0000-0000-0000-000000000000", // nil — shape-valid
            "00000000-0000-4000-8000-000000000001",
            "123e4567-e89b-12d3-a456-426614174000",
            "ffffffff-ffff-ffff-ffff-ffffffffffff",
        ] {
            assert!(is_canonical_device_uuid(ok), "{ok:?} must pass");
        }
        // Refused: every alternate spelling a lenient parser would accept.
        for bad in [
            "",
            "odin-dev",
            "123E4567-e89b-12d3-a456-426614174000", // uppercase hex
            "123e4567e89b12d3a456426614174000",     // compact 32-char
            "{123e4567-e89b-12d3-a456-426614174000}", // braced
            "urn:uuid:123e4567-e89b-12d3-a456-426614174000",
            "123e4567-e89b-12d3-a456-42661417400",   // 35 bytes
            "123e4567-e89b-12d3-a456-4266141740000", // 37 bytes
            "123e4567_e89b_12d3_a456_426614174000",  // wrong separator
            "123e4567-e89b-12d3-a456-42661417400g",  // non-hex
            "123e4567-e89b-12d3-a456-426614174000 ", // trailing space
            "12ье4567-e89b-12d3-a456-426614174000",  // non-ASCII confusable
        ] {
            assert!(!is_canonical_device_uuid(bad), "{bad:?} must refuse");
        }
    }

    #[test]
    fn mint_refuses_a_non_canonical_device_uuid() {
        let root = MeshRoot::generate();
        assert_eq!(
            root.mint(payload_for([9u8; 32], "odin-dev")).err(),
            Some(CertError::NonCanonicalDeviceUuid),
            "the software mint is the first of the two mint sites"
        );
    }

    #[test]
    fn external_mint_refuses_a_non_canonical_device_uuid() {
        let root = MeshRoot::generate();
        assert_eq!(
            external_cert_signing_bytes(
                payload_for([9u8; 32], "odin-dev"),
                ExternalKeyCustody::SecureEnclave,
                &root.root_public_sec1(),
            )
            .err(),
            Some(CertError::NonCanonicalDeviceUuid),
            "the external signing-bytes builder is the second mint site"
        );
    }

    #[test]
    fn verify_refuses_a_non_canonical_device_uuid_from_raw_root_signed_bytes() {
        // The verify half must hold independently of mint: a raw root-signed
        // payload that never passed a mint guard (a compromised or stale
        // signer) still refuses.
        let root = MeshRoot::generate();
        let cert = root.sign_raw_for_tests(&valid_raw_payload(&root, [9u8; 32], "odin-dev"));
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::NonCanonicalDeviceUuid)
        );
    }

    #[test]
    fn snapshot_mint_refuses_a_non_canonical_revocation_entry() {
        let root = MeshRoot::generate();
        let certs = [mint_for(
            &root,
            [1u8; 32],
            "00000000-0000-4000-8000-0000000000da",
        )];
        assert_eq!(
            root.sign_snapshot(2, &certs, &["odin-dev"]).err(),
            Some(CertError::NonCanonicalDeviceUuid),
            "sign_snapshot is the revocation mint site"
        );
    }

    #[test]
    fn revocation_verify_refuses_a_non_canonical_entry_from_raw_signed_bytes() {
        // Verify re-checks what mint refuses — a hand-signed revocation list
        // with a name-shaped entry (every pre-v3 list) fails by name, and a
        // snapshot embedding it hard-errors (the inner-revocation
        // propagation), so a stale name-scoped revocation can never ride a
        // v3 snapshot unnoticed.
        let root = MeshRoot::generate();
        let payload = RevocationPayload {
            seq: 1,
            revoked_device_uuids: vec!["odin-dev".to_string()],
        };
        let bytes = payload.encode_to_vec();
        let sig: Signature = root
            .signing
            .sign(&labeled(REVOCATION_DOMAIN_LABEL_V3, &bytes));
        let list = RevocationList {
            payload: bytes,
            root_sig: sig.to_bytes().to_vec(),
        };
        assert_eq!(
            verify_revocation(&list, &root.root_public_sec1()).err(),
            Some(CertError::NonCanonicalDeviceUuid)
        );

        let snap = root.sign_snapshot_raw_for_tests(&SnapshotPayload {
            format_version: SNAPSHOT_FORMAT_VERSION,
            epoch: 1,
            authority_key_sec1: root.root_public_sec1(),
            certs: vec![mint_for(
                &root,
                [1u8; 32],
                "00000000-0000-4000-8000-0000000000da",
            )],
            revocation: Some(list),
            relays: vec![],
        });
        assert_eq!(
            AuthorizedSet::from_snapshot(&snap, &root.root_public_sec1(), NOW, POLICY).err(),
            Some(CertError::NonCanonicalDeviceUuid)
        );
    }

    #[test]
    fn a_cert_with_a_non_canonical_device_uuid_drops_inside_a_snapshot() {
        // Per-cert drop, not whole-snapshot refusal — the same arm as an
        // expired cert (mint cannot produce one; decision 8's refusal is
        // reserved for duplicate CURRENT bindings).
        let root = MeshRoot::generate();
        let good = mint_for(&root, [1u8; 32], "00000000-0000-4000-8000-0000000000da");
        let bad = root.sign_raw_for_tests(&valid_raw_payload(&root, [2u8; 32], "odin-dev"));
        let snap = root
            .sign_snapshot(1, &[good, bad], &[])
            .expect("sign snapshot");
        let set = AuthorizedSet::from_snapshot(&snap, &root.root_public_sec1(), NOW, POLICY)
            .expect("snapshot verifies; the malformed cert drops");
        assert_eq!(set.len(), 1);
        assert!(!set.contains(&[2u8; 32]));
    }

    // ---- format v3: duplicate current bindings refuse (ADR 0030 d8) ----

    #[test]
    fn a_shared_endpoint_id_refuses_the_whole_snapshot() {
        // Two distinct device_uuids binding ONE EndpointId is an identity
        // split: either name would authenticate as that peer, and
        // device_uuid_of() becomes iteration-order roulette. Up from
        // unchecked (pre-v3 both members were admitted).
        let root = MeshRoot::generate();
        let shared = [0x5a; 32];
        let snap = snapshot_for(
            &root,
            1,
            &[
                (shared, "00000000-0000-4000-8000-0000000000da"),
                (shared, "00000000-0000-4000-8000-0000000000db"),
            ],
            &[],
        );
        assert_eq!(
            AuthorizedSet::from_snapshot(&snap, &root.root_public_sec1(), NOW, POLICY).err(),
            Some(CertError::DuplicateEndpointBinding)
        );
    }

    #[test]
    fn a_shared_capability_key_refuses_the_whole_snapshot() {
        // Two members sharing a capability key means either can sign
        // envelopes that verify as the other's issuer.
        let root = MeshRoot::generate();
        let cap = capability_pub(7);
        let mut a = payload_for([1u8; 32], "00000000-0000-4000-8000-0000000000da");
        a.capability_pubkey = cap.clone();
        let mut b = payload_for([2u8; 32], "00000000-0000-4000-8000-0000000000db");
        b.capability_pubkey = cap;
        let certs = [root.mint(a).unwrap(), root.mint(b).unwrap()];
        let snap = root.sign_snapshot(1, &certs, &[]).expect("sign snapshot");
        assert_eq!(
            AuthorizedSet::from_snapshot(&snap, &root.root_public_sec1(), NOW, POLICY).err(),
            Some(CertError::DuplicateCapabilityBinding)
        );
    }

    #[test]
    fn empty_capability_slots_never_collide() {
        // An empty tag-9 slot means "no capability key", not a shared key —
        // two envelope-less members must both admit.
        let root = MeshRoot::generate();
        let snap = snapshot_for(
            &root,
            1,
            &[
                ([1u8; 32], "00000000-0000-4000-8000-0000000000da"),
                ([2u8; 32], "00000000-0000-4000-8000-0000000000db"),
            ],
            &[],
        );
        let set = AuthorizedSet::from_snapshot(&snap, &root.root_public_sec1(), NOW, POLICY)
            .expect("empty capability slots are not duplicate bindings");
        assert_eq!(set.len(), 2);
    }

    #[test]
    fn a_revoked_members_endpoint_can_rebind_to_a_new_member() {
        // The duplicate-binding check runs over ADMITTED members: a revoked
        // member never enters the set, so its endpoint key may re-bind under
        // a fresh identity — exactly the re-enrollment flow (seats keep
        // their transport keys; identity is the rotatable-attributes model).
        let root = MeshRoot::generate();
        let kept = [0x6b; 32];
        let snap = snapshot_for(
            &root,
            2,
            &[
                (kept, "00000000-0000-4000-8000-0000000000da"),
                (kept, "00000000-0000-4000-8000-0000000000db"),
            ],
            &["00000000-0000-4000-8000-0000000000da"],
        );
        let set = AuthorizedSet::from_snapshot(&snap, &root.root_public_sec1(), NOW, POLICY)
            .expect("the revoked holder never admits, so no duplicate binding exists");
        assert_eq!(set.len(), 1);
        assert_eq!(
            set.device_uuid_of(&kept),
            Some("00000000-0000-4000-8000-0000000000db")
        );
    }

    // ---- confirmation words (ADR 0030 d4 as amended) ----

    #[test]
    fn confirmation_words_render_the_committed_construction() {
        // One vector inline (the full committed set is cross-checked in
        // format_freeze_table.rs): SHA-256 over the DOMAIN-PREFIXED uuid —
        // dropping the label changes every rendering, which the fixture
        // vectors catch.
        assert_eq!(
            confirmation_words("00000000-0000-0000-0000-000000000000").as_deref(),
            Some("undress-table-blue-kansas")
        );
    }

    #[test]
    fn confirmation_words_refuse_a_non_canonical_spelling() {
        // Words for a non-canonical spelling would silently differ from the
        // canonical form's — None, never a divergent rendering.
        assert_eq!(confirmation_words("odin-dev"), None);
        assert_eq!(
            confirmation_words("123E4567-e89b-12d3-a456-426614174000"),
            None
        );
    }

    #[test]
    fn key_binding_words_render_the_committed_construction() {
        // One vector inline (the committed set is cross-checked in
        // format_freeze_table.rs): the all-zeros pair, so a dropped label or
        // a different digest slice shows up as different words here too.
        assert_eq!(
            key_binding_confirmation_words(&[0u8; 32], &[0u8; 32]),
            "diet-sad-friend-red-mobile-south-six-sierra"
        );
    }

    #[test]
    fn key_binding_words_pin_the_concatenation_order_and_length() {
        // endpoint-first is load-bearing: a halves-swapped implementation
        // renders different words (the committed fixture carries the same
        // swapped pair), and the family renders 8 words, not the UUID
        // family's 4.
        let a = [0x01u8; 32];
        let b = [0x02u8; 32];
        assert_ne!(
            key_binding_confirmation_words(&a, &b),
            key_binding_confirmation_words(&b, &a)
        );
        assert_eq!(key_binding_confirmation_words(&a, &b).split('-').count(), 8);
    }

    /// Field 1000, wire type 2: key = (1000 << 3) | 2 = 8002 = varint
    /// [0xC2, 0x3E], then a 3-byte body — far above every real payload tag,
    /// so legitimate format growth never collides with what these arms append.
    const UNKNOWN_PAYLOAD_FIELD: [u8; 6] = [0xC2, 0x3E, 0x03, 0xAA, 0xBB, 0xCC];

    #[test]
    fn a_resigned_unknown_cert_payload_field_verifies_with_known_field_semantics() {
        // The grant plane's payload compatibility rule, pinned on the cert
        // plane it was named after ("the CertPayload discipline"): an unknown
        // payload field the ROOT signed verifies, with semantics equal to the
        // known-field decode. This is the mixed-fleet property — the phone
        // (signer) updates independently of seats (verifiers), and RelayEntry's
        // docs license an additive advisory append within a version. A
        // verifier that re-encodes the decode, or refuses non-canonical
        // received bytes, kills it while every round-trip and golden-vector
        // test stays green (vectors are canonical mint output by construction).
        let root = MeshRoot::generate();
        let original = mint_for(&root, [7u8; 32], "00000000-0000-4000-8000-000000000007");

        let mut appended = original.payload.clone();
        appended.extend_from_slice(&UNKNOWN_PAYLOAD_FIELD);
        let sig: Signature = root.signing.sign(&labeled(CERT_DOMAIN_LABEL_V3, &appended));
        let cert = DeviceCert {
            payload: appended,
            root_sig: sig.to_bytes().to_vec(),
        };

        let verified = verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY)
            .expect("a signature-covered unknown payload field must verify");
        // "Semantically inert" made exact: verify_cert returns the decode,
        // which must EQUAL the known-field decode, field for field.
        assert_eq!(
            verified,
            CertPayload::decode(original.payload.as_slice()).expect("decode")
        );
    }

    #[test]
    fn a_resigned_unknown_snapshot_payload_field_installs_with_known_field_semantics() {
        // The container twin, with BOTH inner artifacts exercised, because
        // their failure modes differ:
        // - a member cert carrying a signature-covered unknown field must
        //   INSTALL — certs drop silently at rebuild, so a cert-only
        //   canonicalizing refactor would read as a quietly shrinking fleet;
        // - the revocation list carrying one must keep VERIFYING — its
        //   failure is a hard Err on the whole snapshot, so a canonicalizing
        //   verify_revocation is a fleet-wide authorization-DoS lever.
        let root = MeshRoot::generate();
        let dev_a = "00000000-0000-4000-8000-00000000000a";
        let dev_b = "00000000-0000-4000-8000-00000000000b";
        let dev_c = "00000000-0000-4000-8000-00000000000c";

        let cert_a = mint_for(&root, [0xAAu8; 32], dev_a);
        let minted_b = mint_for(&root, [0xBBu8; 32], dev_b);
        let mut b_payload = minted_b.payload.clone();
        b_payload.extend_from_slice(&UNKNOWN_PAYLOAD_FIELD);
        let b_sig: Signature = root
            .signing
            .sign(&labeled(CERT_DOMAIN_LABEL_V3, &b_payload));
        let cert_b = DeviceCert {
            payload: b_payload,
            root_sig: b_sig.to_bytes().to_vec(),
        };
        let cert_c = mint_for(&root, [0xCCu8; 32], dev_c);

        let mut rev_bytes = RevocationPayload {
            seq: 3,
            revoked_device_uuids: vec![dev_c.to_string()],
        }
        .encode_to_vec();
        rev_bytes.extend_from_slice(&UNKNOWN_PAYLOAD_FIELD);
        let rev_sig: Signature = root
            .signing
            .sign(&labeled(REVOCATION_DOMAIN_LABEL_V3, &rev_bytes));
        let revocation = RevocationList {
            payload: rev_bytes,
            root_sig: rev_sig.to_bytes().to_vec(),
        };
        assert_eq!(
            verify_revocation(&revocation, &root.root_public_sec1())
                .expect("a signature-covered unknown revocation field must verify")
                .revoked_device_uuids,
            vec![dev_c.to_string()]
        );

        let snap_payload = SnapshotPayload {
            format_version: SNAPSHOT_FORMAT_VERSION,
            epoch: 3,
            authority_key_sec1: root.root_public_sec1(),
            certs: vec![cert_a, cert_b, cert_c],
            revocation: Some(revocation),
            relays: vec![],
        };
        let mut snap_bytes = snap_payload.encode_to_vec();
        snap_bytes.extend_from_slice(&UNKNOWN_PAYLOAD_FIELD);
        let snap_sig: Signature = root
            .signing
            .sign(&labeled(SNAPSHOT_DOMAIN_LABEL_V3, &snap_bytes));
        let snapshot = SignedSnapshot {
            payload: snap_bytes,
            root_sig: snap_sig.to_bytes().to_vec(),
        };

        let set = AuthorizedSet::from_snapshot(&snapshot, &root.root_public_sec1(), NOW, POLICY)
            .expect("a signature-covered unknown snapshot field must install");
        assert_eq!(set.epoch(), 3);
        assert_eq!(
            set.len(),
            2,
            "the unknown-field cert must INSTALL, not drop"
        );
        assert!(
            set.endpoint_of(dev_b).is_some(),
            "the unknown-field cert's member is present"
        );
        assert!(
            set.endpoint_of(dev_c).is_none(),
            "the unknown-field revocation still revokes"
        );
        // Semantically inert at the container: the decode equals the
        // known-field struct the bytes were built from.
        assert_eq!(
            SnapshotPayload::decode(snapshot.payload.as_slice()).expect("decode"),
            snap_payload
        );
    }
}
