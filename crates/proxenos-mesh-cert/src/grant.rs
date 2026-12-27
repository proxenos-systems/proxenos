// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Factor-signed grant records and grant sets (gortyn/1.1, ADR 0029): the
//! third authorization plane's wire format. A grant record is a signature by
//! the mesh root — the human factor, held in the phone's Secure Enclave — over
//! a bounded authorization tuple, verified **offline** at the enforcement
//! point. Where the capability engine answers "may this *session*?" and the
//! capability envelope answers "may this *seat*?", a grant record answers "did
//! a *human* authorize this?"
//!
//! This module owns FORMAT and SIGNATURE only. The class registry, the
//! per-class binding codecs and their partial orders, the verdict logic, and
//! the use-count ledger live in `proxenos-grants`; the [`GrantRecordPayload::binding`]
//! field is deliberately opaque bytes here. That split is what keeps one shared
//! verify path across every enforcement point (ADR 0029 decision 3) while this
//! crate stays pure, offline, and vectored.
//!
//! **Two labels deep, and why.** A grant record is signed under a **per-class**
//! profile ([`GrantProfile`]) and a grant set under [`GrantSetProfile`]
//! — the ADR 0019 `LABEL || payload` discipline, with the voucher (ADR 0028
//! decision 3) as the precedent for adding a parallel family without a format
//! break. The class is inside the signed payload, so cross-class confusion is
//! already impossible; the per-class label buys something else, and it is the
//! reason ADR 0029 decision 1 mandates it: it lets a future **non-root factor
//! be restricted to a class**. An org authority permitted to sign only
//! `ssh-admission` grants is a signer constrained to one label — expressible
//! the moment depth ≥ 2 chains exist (`future/0038`), and unexpressible if
//! every class shared one label. Per-class *and* per-version, so a class may
//! also evolve its own encoding alone.
//!
//! **Records are individually signed; the set binds which are current.** The
//! cert/snapshot shape exactly: a [`GrantRecord`] is standalone-verifiable
//! authorization, and a [`GrantSet`] is the root's signed statement of the
//! current collection plus a monotonic [`GrantSetPayload::seq`]. **Revocation
//! is omission** from the next set (ADR 0029 decision 4) — no new revocation
//! namespace, no snapshot field.
//!
//! **No clock here.** Verification checks structure and signatures; it does not
//! compare `not_before` / `expires_at` against a wall clock. A set installed at
//! T legitimately outlives grants inside it, so the time window is a *use-time*
//! question the enforcement point asks through `proxenos-grants`. What this
//! module does enforce is the FORMAT ceiling on the window
//! ([`GRANT_MAX_VALIDITY_SECS`]), at mint and re-checked at verify. Staying
//! clock-free is also what makes the golden vectors byte-stable.
//!
//! **Grants carry no secrets** (ADR 0029 decision 9). A leaked grant set is
//! authorization metadata, never a credential leak — structural incapacity
//! extends into the grant plane.

use std::collections::BTreeSet;

use p256::ecdsa::signature::{Signer, Verifier};
use p256::ecdsa::{Signature, VerifyingKey};
use prost::Message;
use prost::bytes::Buf;
use prost::encoding::{WireType, decode_key, decode_varint, encoded_len_varint};
use sha2::{Digest, Sha256};

use crate::MeshRoot;
use crate::voucher::valid_pub_sec1;

/// Grant-record format version 1. Trust-affecting evolution adds a new
/// per-class [`GrantProfile`]; accepted and mint-current profiles are tracked
/// separately so old artifacts may remain verifiable without remaining
/// mintable.
pub const GRANT_FORMAT_VERSION_V1: u32 = 1;

/// Grant-set format version 1. Sets are versioned independently of the records
/// they carry: the container may evolve without reissuing every record, and a
/// record may evolve without a new container.
pub const GRANT_SET_FORMAT_VERSION_V1: u32 = 1;

// NOTE: grant domain labels are per-CLASS, per-version, NUL-terminated, and
// APPEND-ONLY-VERSIONED (the CERT_DOMAIN_LABEL precedent): a v2 of any class
// appends a NEW `…-v2\0` constant beside these — an existing label value is
// never edited, and a new class appends a new constant plus its discriminant.

/// Domain label for [`GRANT_CLASS_SSH_ADMISSION`] records (gortyn/phase-2):
/// may this dialer seat reach the SSH ALPN on this target seat.
pub const GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1: &[u8] = b"proxenos-grant-ssh-admission-v1\0";

/// Domain label for [`GRANT_CLASS_SSH_SIGNING`] records (gortyn/phase-3): may
/// this key sign for this destination.
pub const GRANT_SSH_SIGNING_DOMAIN_LABEL_V1: &[u8] = b"proxenos-grant-ssh-signing-v1\0";

/// Domain label for [`GRANT_CLASS_INFERENCE_EGRESS`] records: may this seat
/// spend hosted inference, and how much.
pub const GRANT_INFERENCE_EGRESS_DOMAIN_LABEL_V1: &[u8] = b"proxenos-grant-inference-egress-v1\0";

/// Domain label for [`GRANT_CLASS_PRIVILEGED_COMMAND`] records — the
/// designed-not-implemented class (ADR 0029 decision 8). The label and
/// discriminant exist so the class is a citizen of the model from birth and its
/// eventual arrival is not a format change; **no enforcement point consumes
/// it**, so a minted one authorizes nothing today.
pub const GRANT_PRIVILEGED_COMMAND_DOMAIN_LABEL_V1: &[u8] =
    b"proxenos-grant-privileged-command-v1\0";

/// Domain label for [`GrantSetPayload`] signatures — the container, separate
/// from every record label it carries.
pub const GRANT_SET_DOMAIN_LABEL_V1: &[u8] = b"proxenos-grant-set-v1\0";

/// [`GrantRecordPayload::class`] discriminant: SSH stream admission
/// (gortyn/phase-2), binding = dialer seat → target seat.
pub const GRANT_CLASS_SSH_ADMISSION: u32 = 1;

/// [`GrantRecordPayload::class`] discriminant: ssh-agent signing
/// (gortyn/phase-3), binding = key fingerprint × parsed destination context.
pub const GRANT_CLASS_SSH_SIGNING: u32 = 2;

/// [`GrantRecordPayload::class`] discriminant: hosted inference egress, binding
/// = provider/model subset × request class, with the use-count doubling as the
/// request budget.
pub const GRANT_CLASS_INFERENCE_EGRESS: u32 = 3;

/// [`GrantRecordPayload::class`] discriminant: privileged-command approval —
/// designed only; see [`GRANT_PRIVILEGED_COMMAND_DOMAIN_LABEL_V1`].
pub const GRANT_CLASS_PRIVILEGED_COMMAND: u32 = 4;

/// One accepted grant-record wire profile: the inseparable class, version, and
/// cryptographic-meaning tuple.
///
/// The fields are private so callers cannot manufacture a tuple the registry
/// does not recognize. New profiles are appended as named constants; existing
/// tuples are immutable once artifacts have been signed under them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GrantProfile {
    class: u32,
    format_version: u32,
    domain_label: &'static [u8],
    signature_suite: GrantSignatureSuite,
}

impl GrantProfile {
    /// The grant class discriminant carried by this profile.
    pub const fn class(self) -> u32 {
        self.class
    }

    /// The record format version carried by this profile.
    pub const fn format_version(self) -> u32 {
        self.format_version
    }

    /// The signature-domain label for this exact class/version pair.
    pub const fn domain_label(self) -> &'static [u8] {
        self.domain_label
    }

    /// The signature suite for this exact class/version pair.
    pub const fn signature_suite(self) -> GrantSignatureSuite {
        self.signature_suite
    }
}

/// The closed signature-suite registry selected by grant profiles.
///
/// The suite is never carried in attacker-controlled payload bytes. Changing
/// it requires a new record profile or set version, whose registry entry binds
/// the suite together with its domain label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GrantSignatureSuite {
    /// P-256 ECDSA with SHA-256 and a fixed 64-byte `r || s` signature.
    P256EcdsaSha256Fixed64,
}

/// The SSH-admission v1 record profile.
pub const GRANT_SSH_ADMISSION_PROFILE_V1: GrantProfile = GrantProfile {
    class: GRANT_CLASS_SSH_ADMISSION,
    format_version: GRANT_FORMAT_VERSION_V1,
    domain_label: GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1,
    signature_suite: GrantSignatureSuite::P256EcdsaSha256Fixed64,
};

/// The SSH-signing v1 record profile.
pub const GRANT_SSH_SIGNING_PROFILE_V1: GrantProfile = GrantProfile {
    class: GRANT_CLASS_SSH_SIGNING,
    format_version: GRANT_FORMAT_VERSION_V1,
    domain_label: GRANT_SSH_SIGNING_DOMAIN_LABEL_V1,
    signature_suite: GrantSignatureSuite::P256EcdsaSha256Fixed64,
};

/// The inference-egress v1 record profile.
pub const GRANT_INFERENCE_EGRESS_PROFILE_V1: GrantProfile = GrantProfile {
    class: GRANT_CLASS_INFERENCE_EGRESS,
    format_version: GRANT_FORMAT_VERSION_V1,
    domain_label: GRANT_INFERENCE_EGRESS_DOMAIN_LABEL_V1,
    signature_suite: GrantSignatureSuite::P256EcdsaSha256Fixed64,
};

/// The designed-only privileged-command v1 record profile.
pub const GRANT_PRIVILEGED_COMMAND_PROFILE_V1: GrantProfile = GrantProfile {
    class: GRANT_CLASS_PRIVILEGED_COMMAND,
    format_version: GRANT_FORMAT_VERSION_V1,
    domain_label: GRANT_PRIVILEGED_COMMAND_DOMAIN_LABEL_V1,
    signature_suite: GrantSignatureSuite::P256EcdsaSha256Fixed64,
};

/// Every grant-record profile identity ever assigned by this implementation.
///
/// Append-only: retirement removes an entry from [`SUPPORTED_GRANT_PROFILES`],
/// never from this registry. Keeping historical identities here preserves the
/// crate-wide domain-label collision guard after their reader support ends.
pub const ALL_GRANT_PROFILES: &[GrantProfile] = &[
    GRANT_SSH_ADMISSION_PROFILE_V1,
    GRANT_SSH_SIGNING_PROFILE_V1,
    GRANT_INFERENCE_EGRESS_PROFILE_V1,
    GRANT_PRIVILEGED_COMMAND_PROFILE_V1,
];

/// Every grant-record profile accepted by the production verifier.
///
/// This active acceptance table grows reader-first and may remove an old pair
/// only after its explicit retirement. Every entry must also remain in
/// [`ALL_GRANT_PROFILES`]; adding one per-class v2 entry does not make v2 legal
/// for any other class.
pub const SUPPORTED_GRANT_PROFILES: &[GrantProfile] = ALL_GRANT_PROFILES;

/// The one profile each known class may mint now.
///
/// This contains exactly one accepted profile per class. When a class advances
/// to v2, its v1 profile remains in [`SUPPORTED_GRANT_PROFILES`] for verification
/// while this table moves that class to v2, closing the legacy-mint downgrade.
pub const MINT_CURRENT_GRANT_PROFILES: &[GrantProfile] = &[
    GRANT_SSH_ADMISSION_PROFILE_V1,
    GRANT_SSH_SIGNING_PROFILE_V1,
    GRANT_INFERENCE_EGRESS_PROFILE_V1,
    GRANT_PRIVILEGED_COMMAND_PROFILE_V1,
];

// "Exactly one mint-current profile per class" is a COMPILE error to violate,
// not a test to remember: a second entry for one class would otherwise be
// resolved by list position, silently deciding which version new records are
// signed under. The runtime resolver refuses the same ambiguity for the
// synthetic tables tests build; this covers the production one.
const _: () = {
    let mut i = 0;
    while i < MINT_CURRENT_GRANT_PROFILES.len() {
        let mut j = i + 1;
        while j < MINT_CURRENT_GRANT_PROFILES.len() {
            assert!(
                MINT_CURRENT_GRANT_PROFILES[i].class != MINT_CURRENT_GRANT_PROFILES[j].class,
                "MINT_CURRENT_GRANT_PROFILES must hold exactly one profile per class"
            );
            j += 1;
        }
        i += 1;
    }
};

/// One accepted grant-set wire profile. Set evolution is intentionally
/// independent of the record profiles carried inside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GrantSetProfile {
    format_version: u32,
    domain_label: &'static [u8],
    signature_suite: GrantSignatureSuite,
}

impl GrantSetProfile {
    /// The set format version carried by this profile.
    pub const fn format_version(self) -> u32 {
        self.format_version
    }

    /// The signature-domain label for this set version.
    pub const fn domain_label(self) -> &'static [u8] {
        self.domain_label
    }

    /// The signature suite for this set version.
    pub const fn signature_suite(self) -> GrantSignatureSuite {
        self.signature_suite
    }
}

/// The v1 grant-set profile.
pub const GRANT_SET_PROFILE_V1: GrantSetProfile = GrantSetProfile {
    format_version: GRANT_SET_FORMAT_VERSION_V1,
    domain_label: GRANT_SET_DOMAIN_LABEL_V1,
    signature_suite: GrantSignatureSuite::P256EcdsaSha256Fixed64,
};

/// Every grant-set profile identity ever assigned by this implementation.
///
/// Append-only for the same collision-history reason as
/// [`ALL_GRANT_PROFILES`].
pub const ALL_GRANT_SET_PROFILES: &[GrantSetProfile] = &[GRANT_SET_PROFILE_V1];

/// Every grant-set profile accepted by the production verifier. This active
/// table may remove an old set version only after its fleet-wide retirement
/// gate; every entry remains in [`ALL_GRANT_SET_PROFILES`] forever.
pub const SUPPORTED_GRANT_SET_PROFILES: &[GrantSetProfile] = ALL_GRANT_SET_PROFILES;

/// The grant-set profile new sets may be signed under now.
///
/// An older set profile remains accepted during a reader-first migration but
/// is no longer eligible for new signatures once this constant advances.
pub const MINT_CURRENT_GRANT_SET_PROFILE: GrantSetProfile = GRANT_SET_PROFILE_V1;

/// The hard maximum validity window (365 days) — a FORMAT ceiling enforced at
/// mint and re-enforced at verify, not an operational policy. Standing
/// authorizations are the launch shape (the file-ceremony round trip is a human
/// gesture measured in minutes, so short TTLs would be hostile), which is why
/// this ceiling is generous where the voucher's 30 days is tight.
pub const GRANT_MAX_VALIDITY_SECS: u64 = 365 * 24 * 3600;

/// Maximum bytes in the opaque [`GrantRecordPayload::binding`]. This module
/// cannot interpret a binding, so it bounds one: a ceiling keeps a hostile or
/// buggy signer from making every verifier decode an unbounded blob.
pub const GRANT_MAX_BINDING_BYTES: usize = 4096;

/// Maximum records in one [`GrantSet`]. A format ceiling that bounds the verify
/// loop and the installed footprint; generous for a fleet whose grants are
/// per-seat, per-class. Raising it is a version bump — old verifiers then
/// refuse the larger set, which is the fail-closed direction.
pub const GRANT_SET_MAX_RECORDS: usize = 1024;

/// The hard maximum for [`GrantSetPayload::seq`], enforced at mint AND at
/// verify. It keeps the signed value inside the ceremony rail's lossless JSON
/// integer range and refuses the near-`u64::MAX` poison shape.
///
/// The value is `2^53 - 1`, JavaScript's largest safe integer: the ceremony
/// rail marshals `seq` through JSON, so arbitrary larger values could not
/// survive the round trip with reliable integer semantics.
///
/// **This finite ceiling is not, by itself, an anti-freeze proof.** Its largest
/// accepted value is necessarily terminal under install-iff-greater. The
/// security control is the signing device's owned baseline and `+1` rule; that
/// makes this terminal value unreachable in practice, while the ceiling catches
/// serialization mistakes and grossly out-of-range signer output. A verifier
/// cannot enforce the `+1` rule because it deliberately has no installed-set
/// state.
pub const GRANT_SET_MAX_SEQ: u64 = (1 << 53) - 1;

/// Maximum bytes in [`GrantRecordPayload::grant_id`] — the one identifier
/// string bounded by a ceiling alone. `subject_user`, `seat_device_uuid`, and
/// the set scope are exactly 36 bytes by the canonical UUID grammar (ADR 0030
/// decision 11 subsumed their use of this bound). Bounds what a verifier
/// stores and what an audit line can be made to carry.
pub const GRANT_MAX_ID_BYTES: usize = 128;

/// The signed body of one grant record — ADR 0029 decision 1's authorization
/// tuple. Canonical bytes = `encode_to_vec()` (the [`crate::CertPayload`]
/// discipline). Field tags are **append-only from birth**; the format is
/// golden-vectored in `tests/vectors/`.
///
/// **What append-only does and does not license.** prost drops a tag it does not
/// know, silently. So appending a tag is safe only for something a v1 verifier
/// may correctly *ignore* — an additive fact, never a constraint. Anything a
/// verifier must not ignore fails **open** if appended: old verifiers would drop
/// the new restriction and allow exactly what it was added to forbid. Such a
/// change is a new per-class [`GrantProfile`] with its own version and label,
/// which refuses by name on every verifier that predates it (the fail-closed
/// direction). `human_in_loop` is the worked example — it is here in v1 rather
/// than appended later for precisely this reason.
///
/// Note the deliberate asymmetry with the BINDING inside: `proxenos-grants`
/// decodes a binding canonically (decode, re-encode, byte-compare) and refuses
/// any non-default appended tag there, whereas this record stays append-able —
/// an unknown TAG is accepted and inert. That is intentional: the record's
/// fields are this crate's to evolve, while a binding's bytes are rendered to a
/// human before signing. A reader must not assume the binding's stricter rule
/// extends out here.
///
/// Permissive about unknown *tags* is not permissive about *encodings*. Since
/// the ADR 0029 decision-1 amendment (2026-08-13) these bytes are
/// wire-scanned at verify (`scan_canonical_grant_wire`): one field set has one
/// legal spelling, so a non-minimal varint, a repeated or out-of-order known
/// tag, a `uint32` that would silently truncate, a `bool` outside {0,1}, or a
/// group wire type all refuse — while an unknown tag keeps every latitude,
/// including repeating. The two rules answer different questions and both hold.
#[derive(Clone, PartialEq, Message)]
pub struct GrantRecordPayload {
    /// The selected [`GrantProfile::format_version`]. Stamped by the mint,
    /// never the caller.
    #[prost(uint32, tag = "1")]
    pub format_version: u32,
    /// The grant's identity — the ledger key and the revocation reference. An
    /// **identity, not a replay nonce** (ADR 0029 decision 1): the capability
    /// envelope is deliberately nonce-less because it counts nothing, and
    /// budgets do count, so a grant gets an id and, where counted, a ledger row.
    /// Must be unique within a [`GrantSet`] — a duplicate is a hard error, never
    /// a silent pick. Canonical grammar is one or more lowercase-ASCII
    /// alphanumeric segments separated by single hyphens
    /// (`[a-z0-9]+(?:-[a-z0-9]+)*`). This makes the approval text and ledger
    /// key renderer-stable: whitespace, controls, bidi/zero-width format
    /// characters, and alternate Unicode spellings are unrepresentable.
    #[prost(string, tag = "2")]
    pub grant_id: String,
    /// The subject `UserId` — which seat *user* this authorizes. `UserId` is
    /// the seat abstraction; multi-seat is additive by invariant, so the
    /// subject is carried explicitly rather than assumed to be "the operator".
    /// Canonical wire form is exactly `UserId`'s `Display` form: 36 lowercase
    /// hexadecimal ASCII characters in the hyphenated UUID layout. A parser's
    /// acceptance of uppercase or compact UUID spellings does not make those
    /// alternate bytes canonical.
    #[prost(string, tag = "3")]
    pub subject_user: String,
    /// The seat scope: the cert-bound, fleet-unique `device_uuid` this grant is
    /// valid on. Resolved to a live `EndpointId` through the installed snapshot
    /// at verify time, so a grant survives transport-key rotation. **Never a
    /// hostname** (naming is advisory by invariant) and never a bare transport
    /// key (not fleet-unique, and it rotates).
    #[prost(string, tag = "4")]
    pub seat_device_uuid: String,
    /// The capability class — a closed enum ([`GRANT_CLASS_SSH_ADMISSION`] and
    /// friends). Selects the domain label the signature is made under, so an
    /// unknown class refuses BY NAME before any signature check.
    #[prost(uint32, tag = "5")]
    pub class: u32,
    /// The class-specific binding, **opaque here** — `proxenos-grants` owns the
    /// per-class codec and partial order. Bounded by
    /// [`GRANT_MAX_BINDING_BYTES`].
    ///
    /// Empty is legal *at this layer* (which cannot interpret a binding) and
    /// each class defines what it means for itself. **Every launch class refuses
    /// it**: a wildcard is an affirmative bit inside the binding, never the
    /// absence of bytes, so that widening an authorization is always a field a
    /// human can see change rather than a deletion that reads as narrowing.
    #[prost(bytes = "vec", tag = "6")]
    pub binding: Vec<u8>,
    /// Validity lower bound (unix seconds, **inclusive**).
    #[prost(uint64, tag = "7")]
    pub not_before_unix: u64,
    /// Validity upper bound (unix seconds, **exclusive**: valid while
    /// `now < expires_at_unix` — the [`crate::CapabilityEnvelopePayload`] grain).
    #[prost(uint64, tag = "8")]
    pub expires_at_unix: u64,
    /// The optional use budget. **Absent = unbounded uses within the window**
    /// (the standing-authorization shape); present = a counted budget, spent
    /// against the seat-local ledger. When present it must be `≥ 1` — a
    /// zero-use grant authorizes nothing and is refused at mint rather than
    /// shipped as a puzzle.
    #[prost(uint32, optional, tag = "9")]
    pub use_count: Option<u32>,
    /// Whether using this grant requires a live human decision (ADR 0029
    /// decision 6's **prompt** state; the phase-3 PRD's "explicitly marked
    /// human-in-loop" grants). False = the verdict is decided by the record
    /// alone.
    ///
    /// **Checked from birth, and it must be**, even though nothing can satisfy
    /// it at launch: there is no live factor channel, so a marked grant denies
    /// with the named `prompt_unavailable` reason until one exists. Carrying it
    /// now costs a bool and makes the channel's eventual arrival pure behavior;
    /// appending it later would fail **open**, because the entire purpose of the
    /// mark is to make a grant *weaker* and a verifier that dropped an unknown
    /// field would read a marked grant as an ordinary auto-allow.
    ///
    /// It lives on the record rather than inside a binding because it is
    /// class-agnostic policy about the grant, not a dimension of what the grant
    /// reaches — one field, and one row in the approval surface's generic
    /// header, instead of the same bool three times.
    #[prost(bool, tag = "10")]
    pub human_in_loop: bool,
}

/// A grant record = canonical [`GrantRecordPayload`] bytes + the root signature
/// under its resolved [`GrantProfile`]. For every v1 profile that is P-256 over
/// `profile.domain_label() || payload` (the [`crate::DeviceCert`] container
/// idiom).
///
/// No authority claim rides here, unlike [`GrantSetPayload::authority_key_sec1`]:
/// a record is verified against the pinned root directly, so a record signed by
/// one root simply fails under another. The set carries the claim because its
/// `seq` is authority-scoped.
#[derive(Clone, PartialEq, Message)]
pub struct GrantRecord {
    /// Canonical [`GrantRecordPayload`] bytes (the payload half of the signed
    /// message; the signature covers the class domain label too).
    #[prost(bytes = "vec", tag = "1")]
    pub payload: Vec<u8>,
    /// The mesh-root signature in the encoding selected by the record profile.
    /// Every v1 profile uses a 64-byte `r||s` P-256/ECDSA signature.
    #[prost(bytes = "vec", tag = "2")]
    pub root_sig: Vec<u8>,
}

/// The signed body of a grant set: the root's statement of which grants are
/// current, at a monotonic sequence. Distributed like a snapshot (file, and
/// coordinator publish) and installed under the caller-owned
/// install-iff-greater rule.
#[derive(Clone, PartialEq, Message)]
pub struct GrantSetPayload {
    /// The selected [`GrantSetProfile::format_version`]. Stamped by the signer,
    /// never the caller.
    #[prost(uint32, tag = "1")]
    pub format_version: u32,
    /// The authority-scoped monotonic sequence. The consumer's
    /// install-iff-greater check keys on this; authorities publish from 1 (a
    /// fresh consumer starts at 0). Monotonicity is what makes
    /// revocation-by-omission irreversible: a replayed older set never installs.
    /// The signing device owns the stateful `last_signed_seq + 1` rule; this
    /// format enforces only the nonzero, JSON-safe wire range.
    #[prost(uint64, tag = "2")]
    pub seq: u64,
    /// The issuing authority's SEC1 public key — a **claim, never a key
    /// source**, matched byte-equal against the pinned root anchor exactly as
    /// [`SnapshotPayload::authority_key_sec1`](crate::SnapshotPayload::authority_key_sec1)
    /// is. Living inside the signed payload, it cannot be replayed across
    /// authorities.
    #[prost(bytes = "vec", tag = "3")]
    pub authority_key_sec1: Vec<u8>,
    /// The current grant records. Individually-invalid records inside a validly
    /// signed set **drop silently** at verify (the snapshot's cert discipline)
    /// — one bad record must not deny every other grant in the fleet.
    #[prost(message, repeated, tag = "4")]
    pub records: Vec<GrantRecord>,
    /// Who this set is complete FOR. **Absent = fleet-wide**: the set carries
    /// every current grant for every seat, which is the launch shape. **Present
    /// = complete for that `device_uuid` alone**, and any other seat refuses it.
    ///
    /// This field exists because omission means revocation, so a seat must be
    /// able to tell "this set is complete for me" from "this set was composed
    /// for somebody else". Without it, per-seat distribution is unsound: a grant
    /// set is root-signed but not secret, so handing seat B the set composed for
    /// seat C — a valid artifact with a higher `seq` — would install cleanly on
    /// B and read as "every one of B's grants was omitted", stripping B of all
    /// authorization. Absent costs no bytes on the wire, so fleet-wide
    /// distribution pays nothing for keeping the per-seat option open.
    #[prost(string, optional, tag = "5")]
    pub scope_device_uuid: Option<String>,
    /// When the authority composed this set (unix seconds). Present so a seat
    /// can reason about **staleness**, which `seq` cannot express.
    ///
    /// Install-iff-greater blocks rollback but not *freeze*: a seat holding
    /// `seq=7` cannot otherwise distinguish "7 is the newest set" from "the
    /// operator signed 8 revoking me an hour ago, and my courier never
    /// delivered it". The dangerous case is not a compromised seat — in all
    /// three launch classes the enforcing seat already holds the resource — but
    /// an honest seat behind a hostile or merely broken courier, which is the
    /// ordinary deployment shape. The enforcement layer compares this against a
    /// seat-configured maximum staleness and fails closed; this module stays
    /// clock-free and only carries the field.
    #[prost(uint64, tag = "6")]
    pub issued_at_unix: u64,
    /// The signer-declared refresh cadence (seconds): how often the authority
    /// intends to re-issue this set. **Absent = no declaration** — staleness
    /// policy is then wholly the seat's local configuration. Present ⇒ nonzero
    /// (a zero cadence declares every set stale at birth; refused at mint and
    /// re-enforced at verify, the `use_count` discipline). The enforcement
    /// layer is specified to take `min(signer_declared, locally_configured)` —
    /// narrow-only: a signer can tighten a seat's staleness posture, never
    /// loosen it. **Not yet implemented anywhere**: the enforcement layer, not
    /// `proxenos_grants::verify`, applies this, and that layer does not exist
    /// yet — `verify` compares only against its locally-configured ceiling. The
    /// wire half landed pre-A3 deliberately (appending the field after the
    /// freeze would fail open), while the seat-side narrowing is a ratified
    /// descope gating the first production consumer. Like
    /// `issued_at_unix`, this module stays clock-free and only carries the
    /// field; a duration is not a timestamp, so the golden vectors stay
    /// byte-stable.
    ///
    /// Appended (tag 7) BEFORE the set vectors freeze at A3, deliberately: a
    /// verifier must not ignore a declared cadence, so appending it after the
    /// freeze would fail open — pre-field verifiers would drop the unknown tag
    /// and fall back to local config alone, which is the widening direction
    /// (the `human_in_loop` reasoning; PRD gortyn/phase-1 §Open decisions,
    /// ratified 2026-08-10).
    #[prost(uint64, optional, tag = "7")]
    pub refresh_interval_secs: Option<u64>,
}

/// A grant set = canonical [`GrantSetPayload`] bytes + the root signature under
/// its resolved [`GrantSetProfile`]. For v1 that is P-256 over
/// [`GRANT_SET_DOMAIN_LABEL_V1`]` || payload`. **The signature IS the atomicity**:
/// which grants are current is one signed statement, never a merge of
/// independently-signed pieces.
#[derive(Clone, PartialEq, Message)]
pub struct GrantSet {
    /// Canonical [`GrantSetPayload`] bytes (the exact signed message body).
    #[prost(bytes = "vec", tag = "1")]
    pub payload: Vec<u8>,
    /// The mesh-root signature in the encoding selected by the set profile.
    /// The v1 profile uses a 64-byte `r||s` P-256/ECDSA signature.
    #[prost(bytes = "vec", tag = "2")]
    pub root_sig: Vec<u8>,
}

/// The v1 set profile's VERIFY-side wire view of [`GrantSetPayload`]:
/// tag-for-tag identical, except `records` (tag 4) stays **opaque bytes**, so
/// one undecodable record wrapper cannot fail the whole container decode.
/// prost decodes nested messages eagerly, which would turn a wrapper-body
/// fault into a whole-set `Malformed` — the opposite of the drop granularity
/// the vectors manifest freezes ("a fault INSIDE a wrapper body drops exactly
/// that record"; the Sol post-cut review's finding 1). Verification decodes
/// through this view and decodes each record individually; mint and encoding
/// keep using [`GrantSetPayload`] unchanged.
///
/// **Profile-specific by design** — this is the `GRANT_SET_PROFILE_V1` wire
/// view, not an unversioned parallel schema: a future set profile defines its
/// own view in its own cut, and
/// `the_wire_view_stays_in_lockstep_with_the_set_payload` pins tag/type
/// agreement with the canonical struct. Until per-profile dispatch exists,
/// `a_second_set_profile_requires_wire_view_dispatch` pins the accepted set
/// registry to exactly v1, so this view cannot silently mis-decode a future
/// layout.
#[derive(Clone, PartialEq, Message)]
struct GrantSetPayloadWireV1 {
    #[prost(uint32, tag = "1")]
    format_version: u32,
    #[prost(uint64, tag = "2")]
    seq: u64,
    #[prost(bytes = "vec", tag = "3")]
    authority_key_sec1: Vec<u8>,
    #[prost(bytes = "vec", repeated, tag = "4")]
    records: Vec<Vec<u8>>,
    #[prost(string, optional, tag = "5")]
    scope_device_uuid: Option<String>,
    #[prost(uint64, tag = "6")]
    issued_at_unix: u64,
    #[prost(uint64, optional, tag = "7")]
    refresh_interval_secs: Option<u64>,
}

/// Why a grant record or set failed mint-time validation or verification.
/// Variants map **1:1 onto the append-only reason strings**
/// ([`GrantError::reason`]) that `proxenos-grants` folds into its deny
/// vocabulary and the `grant.denied` audit kind; frozen from birth (the
/// [`crate::EnvelopeError`] discipline).
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum GrantError {
    /// The payload's `format_version` is not one this validator implements —
    /// refused BY NAME (the version gate runs before the signature check, so a
    /// wrong version never surfaces as a bad signature).
    #[error("unsupported grant format_version")]
    UnsupportedVersion,
    /// The version and class are each known, but this exact pair is not an
    /// accepted profile. Per-class evolution must never make the same version
    /// legal for every class accidentally.
    #[error("unsupported grant class/version profile")]
    UnsupportedProfile,
    /// The payload bytes do not decode, an identifier is non-canonical, a
    /// required field is empty, an identifier/binding exceeds its ceiling, a
    /// set sequence is zero, or the validity window is empty or inverted. A
    /// well-behaved signer never emits any of these.
    #[error("malformed grant")]
    Malformed,
    /// The `class` is not a known class — fail closed, and refused BY NAME
    /// before the signature, because the class *selects* the domain label the
    /// signature would be checked under.
    #[error("unknown grant class")]
    UnknownClass,
    /// A caller supplied a profile that does not match the payload class or
    /// version carried by the signing bytes.
    #[error("grant profile does not match the payload")]
    ProfileMismatch,
    /// The profile remains accepted for old artifacts but is no longer the
    /// profile this signer may use for new records or sets.
    #[error("grant profile is not current for minting")]
    ProfileNotMintCurrent,
    /// A caller-supplied root public key does not parse as a full 65-byte SEC1
    /// P-256 point.
    #[error("bad grant authority key")]
    BadAuthorityKey,
    /// The set's `authority_key_sec1` claim is not byte-equal to the pinned
    /// root anchor — a set from another mesh.
    #[error("grant set authority does not match the pinned root")]
    AuthorityMismatch,
    /// The set carries a [`GrantSetPayload::scope_device_uuid`] naming a
    /// different seat. Refused rather than installed, because installing a set
    /// composed for someone else would read as "all my grants were revoked".
    #[error("grant set is scoped to a different seat")]
    ScopeMismatch,
    /// The signature bytes are not well-formed for the resolved profile's
    /// signature suite — distinct from [`Self::BadSignature`] (well-formed but
    /// non-verifying). Every v1 profile expects a 64-byte `r||s` value.
    #[error("bad grant signature encoding")]
    BadSignatureEncoding,
    /// The signature did not verify under the pinned root — a wrong signer or a
    /// tampered artifact.
    #[error("bad grant signature")]
    BadSignature,
    /// `use_count` is present and zero. A zero-use grant authorizes nothing;
    /// refused at the source rather than shipped as a puzzle.
    #[error("grant use_count is zero")]
    ZeroUseCount,
    /// The validity window is empty/inverted, or exceeds
    /// [`GRANT_MAX_VALIDITY_SECS`] — refused at mint and re-enforced at verify.
    #[error("grant validity window exceeds the hard maximum")]
    ValidityWindowExceedsMax,
    /// The set carries more than [`GRANT_SET_MAX_RECORDS`] records.
    #[error("grant set exceeds the record ceiling")]
    TooManyRecords,
    /// Two records in one set share a `grant_id`. The id is the ledger key, so
    /// an ambiguous one is a hard error — silently picking a winner would make
    /// a budget mean whichever record the decoder happened to see first.
    #[error("duplicate grant id in set")]
    DuplicateGrantId,
    /// An assemble function was handed signing bytes that do not carry the
    /// expected label (a stale or cross-typed signer output).
    #[error("grant signing bytes carry the wrong label")]
    SigningBytesLabelMismatch,
    /// [`GrantSetPayload::seq`] exceeds [`GRANT_SET_MAX_SEQ`]. A hard error at
    /// verify as well as at mint: the ceiling keeps the signed value in the
    /// ceremony rail's lossless JSON integer range and rejects grossly
    /// out-of-range signer output. It does not replace the signing device's
    /// stateful `last_signed_seq + 1` rule.
    #[error("grant set seq exceeds the maximum")]
    SeqExceedsMax,
    /// [`GrantSetPayload::refresh_interval_secs`] is present and zero. A zero
    /// refresh cadence declares every set stale at birth; refused at the
    /// source rather than shipped as a puzzle (the [`Self::ZeroUseCount`]
    /// reasoning, applied to the set's one declared-cadence field).
    #[error("grant set refresh_interval_secs is zero")]
    ZeroRefreshInterval,
    /// The signed payload bytes decode, but not unambiguously: a non-minimal
    /// varint, a group wire type, a repeated or out-of-order known tag, a
    /// varint outside its declared type, or a truncated/overrun frame. A
    /// well-behaved signer never emits any of these, and a second
    /// implementation may legitimately read them differently — which is the
    /// reason they are refused rather than tolerated (ADR 0029 decision 1, the
    /// 2026-08-13 amendment). Distinct from [`Self::Malformed`], whose doc
    /// enumerates *semantic* faults: at the A3 cross-language gate, "the
    /// encoder emitted an overlong length prefix" and "the grant_id has an
    /// underscore" are different bugs with different owners.
    #[error("non-canonical grant wire encoding")]
    NonCanonicalWire,
}

impl GrantError {
    /// Every variant.
    const ALL: [Self; 19] = [
        Self::UnsupportedVersion,
        Self::UnsupportedProfile,
        Self::Malformed,
        Self::UnknownClass,
        Self::ProfileMismatch,
        Self::ProfileNotMintCurrent,
        Self::BadAuthorityKey,
        Self::AuthorityMismatch,
        Self::ScopeMismatch,
        Self::BadSignatureEncoding,
        Self::BadSignature,
        Self::ZeroUseCount,
        Self::ValidityWindowExceedsMax,
        Self::TooManyRecords,
        Self::DuplicateGrantId,
        Self::SigningBytesLabelMismatch,
        Self::SeqExceedsMax,
        Self::ZeroRefreshInterval,
        Self::NonCanonicalWire,
    ];

    /// `word` if it is one of [`Self::reason`]'s: for a word that came from another seat.
    pub fn known_reason(word: &str) -> Option<&'static str> {
        Self::ALL
            .iter()
            .map(Self::reason)
            .find(|known| *known == word)
    }

    /// The append-only reason string. Frozen from birth; a new failure mode is
    /// a NEW variant + string, never a rename.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::UnsupportedVersion => "unsupported_version",
            Self::UnsupportedProfile => "unsupported_profile",
            Self::Malformed => "malformed",
            Self::UnknownClass => "unknown_class",
            Self::ProfileMismatch => "profile_mismatch",
            Self::ProfileNotMintCurrent => "profile_not_mint_current",
            Self::BadAuthorityKey => "bad_authority_key",
            Self::AuthorityMismatch => "authority_mismatch",
            Self::ScopeMismatch => "scope_mismatch",
            Self::BadSignatureEncoding => "bad_signature_encoding",
            Self::BadSignature => "bad_signature",
            Self::ZeroUseCount => "zero_use_count",
            Self::ValidityWindowExceedsMax => "validity_window_exceeds_max",
            Self::TooManyRecords => "too_many_records",
            Self::DuplicateGrantId => "duplicate_grant_id",
            Self::SigningBytesLabelMismatch => "signing_bytes_label_mismatch",
            Self::SeqExceedsMax => "seq_exceeds_max",
            Self::ZeroRefreshInterval => "zero_refresh_interval",
            Self::NonCanonicalWire => "non_canonical_wire",
        }
    }
}

const fn is_known_grant_class(class: u32) -> bool {
    matches!(
        class,
        GRANT_CLASS_SSH_ADMISSION
            | GRANT_CLASS_SSH_SIGNING
            | GRANT_CLASS_INFERENCE_EGRESS
            | GRANT_CLASS_PRIVILEGED_COMMAND
    )
}

fn resolve_grant_profile_in(
    profiles: &[GrantProfile],
    class: u32,
    format_version: u32,
) -> Result<GrantProfile, GrantError> {
    if format_version == 0
        || format_version == u32::MAX
        || !profiles
            .iter()
            .any(|profile| profile.format_version == format_version)
    {
        return Err(GrantError::UnsupportedVersion);
    }
    if !is_known_grant_class(class) {
        return Err(GrantError::UnknownClass);
    }
    profiles
        .iter()
        .copied()
        .find(|profile| profile.class == class && profile.format_version == format_version)
        .ok_or(GrantError::UnsupportedProfile)
}

/// Resolve an accepted grant-record profile by its complete wire identity.
///
/// Resolution is version-first, then class, then pair: a wholly unknown
/// version returns [`GrantError::UnsupportedVersion`], a wholly unknown class
/// returns [`GrantError::UnknownClass`], and a known class at a known version
/// whose pair is absent returns [`GrantError::UnsupportedProfile`].
pub fn resolve_grant_profile(class: u32, format_version: u32) -> Result<GrantProfile, GrantError> {
    resolve_grant_profile_in(SUPPORTED_GRANT_PROFILES, class, format_version)
}

fn resolve_mint_current_grant_profile_in(
    profiles: &[GrantProfile],
    class: u32,
) -> Result<GrantProfile, GrantError> {
    if !is_known_grant_class(class) {
        return Err(GrantError::UnknownClass);
    }
    let mut matching = profiles.iter().copied().filter(|p| p.class == class);
    let current = matching.next().ok_or(GrantError::ProfileNotMintCurrent)?;
    if matching.next().is_some() {
        // Two mint-current profiles for one class. A `find()` here would pick
        // by LIST POSITION, choosing which version new records are signed under
        // by accident of ordering — a legacy-format downgrade that no error
        // surface would ever mention. Refuse the ambiguity instead.
        return Err(GrantError::ProfileMismatch);
    }
    Ok(current)
}

/// Resolve the one profile new records of `class` may be minted under now.
///
/// Older profiles can remain in [`SUPPORTED_GRANT_PROFILES`] so their artifacts
/// verify, but they are deliberately absent from this mint-current resolver.
pub fn resolve_mint_current_grant_profile(class: u32) -> Result<GrantProfile, GrantError> {
    let current = resolve_mint_current_grant_profile_in(MINT_CURRENT_GRANT_PROFILES, class)?;
    let accepted = resolve_grant_profile(current.class, current.format_version)?;
    if accepted != current {
        return Err(GrantError::ProfileMismatch);
    }
    Ok(current)
}

fn resolve_grant_set_profile_in(
    profiles: &[GrantSetProfile],
    format_version: u32,
) -> Result<GrantSetProfile, GrantError> {
    if format_version == 0 || format_version == u32::MAX {
        return Err(GrantError::UnsupportedVersion);
    }
    profiles
        .iter()
        .copied()
        .find(|profile| profile.format_version == format_version)
        .ok_or(GrantError::UnsupportedVersion)
}

/// Resolve an accepted grant-set profile by its independently-versioned wire
/// identity.
pub fn resolve_grant_set_profile(format_version: u32) -> Result<GrantSetProfile, GrantError> {
    resolve_grant_set_profile_in(SUPPORTED_GRANT_SET_PROFILES, format_version)
}

/// Return the one grant-set profile new sets may be signed under now.
pub const fn mint_current_grant_set_profile() -> GrantSetProfile {
    MINT_CURRENT_GRANT_SET_PROFILE
}

/// The grant ids that appear more than once among `records`. Every copy of a
/// duplicated id is dropped at verify: the id is the ledger key, so honouring
/// either copy would make a budget mean whichever record the decoder happened to
/// see first.
fn duplicated_ids<'a>(records: impl IntoIterator<Item = &'a GrantRecord>) -> BTreeSet<String> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut duplicated: BTreeSet<String> = BTreeSet::new();
    for record in records {
        if let Ok(decoded) = GrantRecordPayload::decode(record.payload.as_slice())
            && !seen.insert(decoded.grant_id.clone())
        {
            duplicated.insert(decoded.grant_id);
        }
    }
    duplicated
}

/// The wire grammar for an approval-visible id and ledger key. Keeping this a
/// positive ASCII profile avoids depending on a renderer's Unicode tables or
/// normalization behavior across the Rust and Swift implementations. A relay
/// entry's name and region are held to the same grammar at mint
/// ([`crate::relay_entry_input_error`]), for the same reason.
pub fn is_canonical_grant_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    let is_alphanumeric = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();

    !bytes.is_empty()
        && bytes.len() <= GRANT_MAX_ID_BYTES
        && bytes.first().is_some_and(|byte| is_alphanumeric(*byte))
        && bytes.last().is_some_and(|byte| is_alphanumeric(*byte))
        && bytes
            .iter()
            .all(|byte| is_alphanumeric(*byte) || *byte == b'-')
        && !bytes.windows(2).any(|pair| pair == b"--")
}

/// `proxenos_types::UserId` displays a UUID in this exact form — the same
/// canonical grammar [`crate::is_canonical_device_uuid`] pins, so the one
/// predicate serves both positions and the two cannot drift apart.
fn is_canonical_subject_user(value: &str) -> bool {
    crate::is_canonical_device_uuid(value)
}

/// Shape-check a record payload — everything that is a property of the FORMAT
/// rather than of the clock or of policy. Shared by mint and verify (the
/// [`crate::verify_cert`] discipline), so a verifier can never admit what a mint
/// would have refused.
fn check_record_shape(payload: &GrantRecordPayload) -> Result<(), GrantError> {
    if !is_canonical_grant_id(&payload.grant_id)
        || !is_canonical_subject_user(&payload.subject_user)
        // The seat is the most approval-visible field in a grant — "authorize
        // X on seat Y" — and since the fleet re-enrolled under phone-allocated
        // identity it carries the canonical device-UUID grammar (ADR 0030
        // decision 10), which subsumes the emptiness/length bounds and the
        // frozen scalar rule this arm used to spell out (decision 11): a
        // 36-byte lowercase-hex-and-hyphen string can hide no invisible,
        // confusable, or oversized identifier. Shared by mint and verify;
        // the binding dialer/requester sets enforce the same grammar per
        // element, so all four device_uuid positions carry one rule.
        || !crate::is_canonical_device_uuid(&payload.seat_device_uuid)
        || payload.binding.len() > GRANT_MAX_BINDING_BYTES
    {
        return Err(GrantError::Malformed);
    }
    if payload.use_count == Some(0) {
        return Err(GrantError::ZeroUseCount);
    }
    let window = payload
        .expires_at_unix
        .checked_sub(payload.not_before_unix)
        .ok_or(GrantError::Malformed)?;
    if window == 0 {
        return Err(GrantError::Malformed);
    }
    if window > GRANT_MAX_VALIDITY_SECS {
        return Err(GrantError::ValidityWindowExceedsMax);
    }
    Ok(())
}

/// The value domain one KNOWN grant-plane field's wire bytes may carry.
#[derive(Clone, Copy)]
enum GrantWireKind {
    /// prost `uint32` / `optional uint32`: a varint that must fit `u32`.
    VarintU32,
    /// prost `uint64` / `optional uint64`: a varint over the whole `u64` range.
    VarintU64,
    /// prost `bool`: a varint that must be exactly 0 or 1.
    VarintBool,
    /// prost `string` / `bytes`: a length-delimited body, NOT descended into.
    Bytes,
    /// A nested message, descended once under the given table.
    Nested(&'static [GrantWireField]),
}

/// One row of a message's wire spec — the table [`scan_canonical_grant_wire`]
/// reads. A tag absent from the table is an UNKNOWN tag, which stays legal.
struct GrantWireField {
    tag: u32,
    kind: GrantWireKind,
    /// True for exactly one field in the grant plane: [`GrantSetPayload::records`].
    repeated: bool,
}

/// [`GrantRecordPayload`]'s wire spec. Tags 1–10, none repeated.
///
/// Tag 6 (`binding`) is [`GrantWireKind::Bytes`] and deliberately NOT descended:
/// `proxenos-grants` owns that plane under a strictly stronger rule (decode,
/// re-encode, byte-compare), and the two regimes stay separate.
const GRANT_RECORD_WIRE_FIELDS: &[GrantWireField] = &[
    GrantWireField {
        tag: 1,
        kind: GrantWireKind::VarintU32,
        repeated: false,
    },
    GrantWireField {
        tag: 2,
        kind: GrantWireKind::Bytes,
        repeated: false,
    },
    GrantWireField {
        tag: 3,
        kind: GrantWireKind::Bytes,
        repeated: false,
    },
    GrantWireField {
        tag: 4,
        kind: GrantWireKind::Bytes,
        repeated: false,
    },
    GrantWireField {
        tag: 5,
        kind: GrantWireKind::VarintU32,
        repeated: false,
    },
    GrantWireField {
        tag: 6,
        kind: GrantWireKind::Bytes,
        repeated: false,
    },
    GrantWireField {
        tag: 7,
        kind: GrantWireKind::VarintU64,
        repeated: false,
    },
    GrantWireField {
        tag: 8,
        kind: GrantWireKind::VarintU64,
        repeated: false,
    },
    GrantWireField {
        tag: 9,
        kind: GrantWireKind::VarintU32,
        repeated: false,
    },
    GrantWireField {
        tag: 10,
        kind: GrantWireKind::VarintBool,
        repeated: false,
    },
];

/// The [`GrantRecord`] WRAPPER's wire spec — payload at tag 1, signature at tag
/// 2, the framing `tests/vectors/README.md` already freezes normatively.
///
/// Reached only as the nested table of [`GrantSetPayload::records`]. Tag 1 is
/// [`GrantWireKind::Bytes`], not descended: those bytes need the RECORD table,
/// and they get it at their own call site in [`verify_grant_record`].
const GRANT_RECORD_CONTAINER_WIRE_FIELDS: &[GrantWireField] = &[
    GrantWireField {
        tag: 1,
        kind: GrantWireKind::Bytes,
        repeated: false,
    },
    GrantWireField {
        tag: 2,
        kind: GrantWireKind::Bytes,
        repeated: false,
    },
];

/// [`GrantSetPayload`]'s wire spec. Tag 4 is the one repeated field in the
/// whole grant plane, and the one nested descent.
const GRANT_SET_WIRE_FIELDS: &[GrantWireField] = &[
    GrantWireField {
        tag: 1,
        kind: GrantWireKind::VarintU32,
        repeated: false,
    },
    GrantWireField {
        tag: 2,
        kind: GrantWireKind::VarintU64,
        repeated: false,
    },
    GrantWireField {
        tag: 3,
        kind: GrantWireKind::Bytes,
        repeated: false,
    },
    GrantWireField {
        tag: 4,
        kind: GrantWireKind::Nested(GRANT_RECORD_CONTAINER_WIRE_FIELDS),
        repeated: true,
    },
    GrantWireField {
        tag: 5,
        kind: GrantWireKind::Bytes,
        repeated: false,
    },
    GrantWireField {
        tag: 6,
        kind: GrantWireKind::VarintU64,
        repeated: false,
    },
    GrantWireField {
        tag: 7,
        kind: GrantWireKind::VarintU64,
        repeated: false,
    },
];

/// Refuse encoding ambiguity in grant-plane payload bytes, while still accepting
/// the unknown TAGS ADR 0029 decision 1 ratifies (amended 2026-08-13).
///
/// prost decodes permissively, so one authorization has many legal spellings: a
/// non-minimal varint, a `uint32` that silently truncates, a `bool` spelled by
/// any nonzero value, a repeated non-repeated tag (last-wins), a split repeated
/// run (concatenates), or a proto3 group. Each is a distinct byte string a
/// second implementation could read differently — and the golden vectors cannot
/// see any of it, because every vector is produced by our own already-canonical
/// encoder.
///
/// The eight rules, in the order this walk applies them:
/// 1. varint keys, length prefixes, and values are all MINIMALLY encoded;
/// 2. a varint on a KNOWN tag fits its declared type;
/// 3. group wire types (3/4) refuse — proto3 has none;
/// 4. tags appear in NON-DECREASING order;
/// 5. a known, non-repeated tag never repeats;
/// 6. a known tag carries the wire type its declared type implies;
/// 7. unknown tags are accepted, may repeat, and may carry any of the four
///    legal wire types — rules 1, 3, 4 and 8 still apply to them;
/// 8. the walk ends exactly at the buffer end — no partial key, partial varint,
///    length running past the end, or trailing bytes — and no field key above
///    the wire grammar's ceiling: a key varint above `u32::MAX` (equivalently
///    a tag above 2^29 − 1, protobuf's own field-number bound) refuses.
///    `prost::encoding::decode_key` enforces the ceiling structurally; it is
///    stated here so a second implementation cannot miss it (the post-cut
///    review's F1).
///
/// Rules 4 and 5 together give repeated-run contiguity for free: a split run
/// puts a different tag between two occurrences, which violates rule 4 in one
/// direction or the other.
///
/// Rule 7's scoping to KNOWN tags is what preserves the append-only evolution
/// path — a future additive field may legitimately be `repeated`, and a v1
/// verifier cannot know which unknown tags are plural.
///
/// **Grant plane only.** `mod grant` is private (`lib.rs` re-exports
/// selectively), so this function is mechanically unreachable from the cert,
/// revocation, snapshot, envelope and voucher paths. That is deliberate and
/// is the enforcement — but NOT because a scan would invalidate bytes seats
/// already hold: ADR 0029's scope correction retired that first rationale
/// (every live artifact on those planes came from our own canonical encoder,
/// so the scan would be a pure acceptance narrowing there too). The standing
/// reasons: encoding latitude becomes divergence only when a second
/// implementation reads a plane, and only the grant plane has one (the A3
/// independent derivation); and enabling a new refusal path on planes with
/// live fleet artifacts is a rollout to sequence deliberately — scan the
/// live bytes first, then enforce (`future/0070`'s voucher trigger) — never
/// a silent flip.
fn scan_canonical_grant_wire(bytes: &[u8], known: &[GrantWireField]) -> Result<(), GrantError> {
    let mut nested = Vec::new();
    walk_grant_wire(bytes, known, &mut nested)?;
    // Both tables reached this way — the record payload and the record wrapper
    // — declare no nested field, so nothing can land here.
    debug_assert!(nested.is_empty());
    Ok(())
}

/// [`scan_canonical_grant_wire`] for a [`GrantSetPayload`], returning the
/// wire-order indices of [`GrantSetPayload::records`] whose [`GrantRecord`]
/// WRAPPER is ambiguously encoded.
///
/// Those indices DROP rather than failing the set, joining the individually
/// unverifiable records — because revocation is by omission, and a set that
/// cannot install is a set that cannot deliver revocations. Failing the whole
/// set here would leave the seat on its previous set with the very grant the
/// operator was revoking still live: fail-open in the one direction that
/// matters. Dropping is fail-closed — a dropped record is more revoked, never
/// less — at the cost of a bystander grant going dark until the next set.
///
/// The set's OWN framing still hard-errors: a fault in the set payload's tags,
/// or in a tag-4 field's length prefix, is a property of the bytes the root
/// signed as a container — a [`GrantError::NonCanonicalWire`] hard error,
/// beside the container's other shape refusals. Only faults INSIDE a wrapper
/// body are per-record.
///
/// Index N is `payload.records[N]`: prost appends repeated fields in encounter
/// order, so the Nth tag-4 occurrence is the Nth decoded record.
fn scan_canonical_grant_set_wire(bytes: &[u8]) -> Result<Vec<usize>, GrantError> {
    let mut nested = Vec::new();
    walk_grant_wire(bytes, GRANT_SET_WIRE_FIELDS, &mut nested)?;
    Ok(nested)
}

/// The shared walk. A failure inside a nested field's body pushes that field's
/// occurrence index to `nested_failures` instead of returning `Err`; every other
/// fault is an `Err`.
fn walk_grant_wire(
    bytes: &[u8],
    known: &[GrantWireField],
    nested_failures: &mut Vec<usize>,
) -> Result<(), GrantError> {
    let mut buf: &[u8] = bytes;
    let mut last_tag: Option<u32> = None;
    let mut nested_index = 0usize;

    while buf.has_remaining() {
        let before = buf.remaining();
        let (tag, wire_type) = decode_key(&mut buf).map_err(|_| GrantError::NonCanonicalWire)?;
        // Rule 1, the key. `decode_key` rejects tag 0 and wire types >= 6 but
        // NOT an overlong key varint, so `[0x88, 0x00]` would otherwise be an
        // accepted second spelling of tag 1 — and the channel by which a second
        // occurrence of a tag sneaks past anything matching on literal key bytes.
        let key = (u64::from(tag) << 3) | wire_type as u64;
        if before - buf.remaining() != encoded_len_varint(key) {
            return Err(GrantError::NonCanonicalWire);
        }

        let field = known.iter().find(|f| f.tag == tag);

        if let Some(previous) = last_tag {
            // Rule 4.
            if tag < previous {
                return Err(GrantError::NonCanonicalWire);
            }
            // Rule 5 — under rule 4 a repeat is exactly `tag == previous`. An
            // unknown tag defaults to repeatable: rule 7.
            if tag == previous && !field.is_none_or(|f| f.repeated) {
                return Err(GrantError::NonCanonicalWire);
            }
        }
        last_tag = Some(tag);

        // Rule 6.
        if let Some(f) = field {
            let expected = match f.kind {
                GrantWireKind::VarintU32 | GrantWireKind::VarintU64 | GrantWireKind::VarintBool => {
                    WireType::Varint
                }
                GrantWireKind::Bytes | GrantWireKind::Nested(_) => WireType::LengthDelimited,
            };
            if wire_type != expected {
                return Err(GrantError::NonCanonicalWire);
            }
        }

        match wire_type {
            WireType::Varint => {
                let before = buf.remaining();
                let value = decode_varint(&mut buf).map_err(|_| GrantError::NonCanonicalWire)?;
                // Rule 1, the value.
                if before - buf.remaining() != encoded_len_varint(value) {
                    return Err(GrantError::NonCanonicalWire);
                }
                // Rule 2. prost's `uint32` arm is `value as u32`, so without
                // this a MINIMAL 5-byte varint of 0x1_0000_0001 in `class`
                // truncates to 1 and resolves the ssh-admission label; `bool`
                // is `value != 0`, so `true` would have 2^64-1 spellings inside
                // an artifact a human approved.
                if let Some(f) = field {
                    let in_range = match f.kind {
                        GrantWireKind::VarintU32 => value <= u64::from(u32::MAX),
                        GrantWireKind::VarintBool => value <= 1,
                        // `VarintU64` spans the type; `Bytes`/`Nested` are
                        // unreachable here — rule 6 already required Varint.
                        _ => true,
                    };
                    if !in_range {
                        return Err(GrantError::NonCanonicalWire);
                    }
                }
            }
            WireType::LengthDelimited => {
                let before = buf.remaining();
                let len = decode_varint(&mut buf).map_err(|_| GrantError::NonCanonicalWire)?;
                // Rule 1, the length prefix.
                if before - buf.remaining() != encoded_len_varint(len) {
                    return Err(GrantError::NonCanonicalWire);
                }
                let len = usize::try_from(len).map_err(|_| GrantError::NonCanonicalWire)?;
                // Rule 8 — a checked refusal, never a slice panic.
                if buf.remaining() < len {
                    return Err(GrantError::NonCanonicalWire);
                }
                let (body, rest) = buf.split_at(len);
                buf = rest;
                if let Some(GrantWireField {
                    kind: GrantWireKind::Nested(child),
                    ..
                }) = field
                {
                    // Per-record, not per-set — see `scan_canonical_grant_set_wire`
                    // for why a malformed wrapper must not deny the whole set.
                    if walk_grant_wire(body, child, &mut Vec::new()).is_err() {
                        nested_failures.push(nested_index);
                    }
                    nested_index += 1;
                }
            }
            WireType::SixtyFourBit => {
                if buf.remaining() < 8 {
                    return Err(GrantError::NonCanonicalWire);
                }
                buf.advance(8);
            }
            WireType::ThirtyTwoBit => {
                if buf.remaining() < 4 {
                    return Err(GrantError::NonCanonicalWire);
                }
                buf.advance(4);
            }
            // Rule 3. prost's `skip_field` implements the whole group grammar
            // for unknown tags; proto3 does not have groups, so the frozen wire
            // grammar has exactly four wire types and a second implementation
            // never writes a second framing layer for fields it will ignore.
            WireType::StartGroup | WireType::EndGroup => {
                return Err(GrantError::NonCanonicalWire);
            }
        }
    }

    Ok(())
}

/// [`GrantRecordPayload`]'s canonical bytes, asserting the mint never emits what
/// [`scan_canonical_grant_wire`] would refuse (the `encode_binding` idiom).
///
/// `debug_assert!` rather than a checked error: the property cannot vary with
/// input — prost's encoder is canonical for all inputs or for none — so tests
/// catch a regression categorically, and a real error arm would be an
/// unreachable one meaning "prost broke".
fn encoded_grant_record_payload(payload: &GrantRecordPayload) -> Vec<u8> {
    let bytes = payload.encode_to_vec();
    debug_assert!(
        scan_canonical_grant_wire(&bytes, GRANT_RECORD_WIRE_FIELDS).is_ok(),
        "the grant record mint must never emit bytes the wire scan refuses"
    );
    bytes
}

/// The [`GrantSetPayload`] twin of [`encoded_grant_record_payload`].
fn encoded_grant_set_payload(payload: &GrantSetPayload) -> Vec<u8> {
    let bytes = payload.encode_to_vec();
    debug_assert!(
        scan_canonical_grant_wire(&bytes, GRANT_SET_WIRE_FIELDS).is_ok(),
        "the grant set mint must never emit bytes the wire scan refuses"
    );
    bytes
}

fn grant_signing_message(
    suite: GrantSignatureSuite,
    domain_label: &[u8],
    payload: &[u8],
) -> Vec<u8> {
    match suite {
        GrantSignatureSuite::P256EcdsaSha256Fixed64 => crate::labeled(domain_label, payload),
    }
}

fn sign_grant_message(
    root: &MeshRoot,
    suite: GrantSignatureSuite,
    domain_label: &[u8],
    payload: &[u8],
) -> Vec<u8> {
    let message = grant_signing_message(suite, domain_label, payload);
    match suite {
        GrantSignatureSuite::P256EcdsaSha256Fixed64 => {
            let signature: Signature = root.signing.sign(&message);
            signature.to_bytes().to_vec()
        }
    }
}

fn verify_grant_signature(
    suite: GrantSignatureSuite,
    domain_label: &[u8],
    payload: &[u8],
    signature: &[u8],
    root: &VerifyingKey,
) -> Result<(), GrantError> {
    match suite {
        GrantSignatureSuite::P256EcdsaSha256Fixed64 => {
            let signature =
                Signature::from_slice(signature).map_err(|_| GrantError::BadSignatureEncoding)?;
            root.verify(
                &grant_signing_message(suite, domain_label, payload),
                &signature,
            )
            .map_err(|_| GrantError::BadSignature)
        }
    }
}

fn prepare_record_with_profiles(
    profile: GrantProfile,
    payload: &mut GrantRecordPayload,
    supported: &[GrantProfile],
    mint_current: &[GrantProfile],
) -> Result<(), GrantError> {
    let accepted = resolve_grant_profile_in(supported, profile.class, profile.format_version)?;
    if accepted != profile || payload.class != profile.class {
        return Err(GrantError::ProfileMismatch);
    }
    if resolve_mint_current_grant_profile_in(mint_current, profile.class)? != profile {
        return Err(GrantError::ProfileNotMintCurrent);
    }
    payload.format_version = profile.format_version;
    check_record_shape(payload)?;
    Ok(())
}

fn ensure_mint_current_grant_set_profile_in(
    profile: GrantSetProfile,
    supported: &[GrantSetProfile],
    mint_current: GrantSetProfile,
) -> Result<(), GrantError> {
    if resolve_grant_set_profile_in(supported, profile.format_version)? != profile {
        return Err(GrantError::ProfileMismatch);
    }
    if profile != mint_current {
        return Err(GrantError::ProfileNotMintCurrent);
    }
    Ok(())
}

impl MeshRoot {
    /// Mint a grant record under `profile`: stamp its format version, validate
    /// what a well-behaved signer never emits, and sign the profile-selected
    /// message using the profile-selected signature suite.
    ///
    /// Timestamps are the caller's — this crate stays clock-free, which is what
    /// makes the golden vectors byte-stable.
    ///
    /// The software root is the spike and test path; the real fleet's root
    /// lives in the phone's Secure Enclave and signs through
    /// [`grant_record_signing_bytes`] / [`assemble_grant_record`].
    pub fn mint_grant_record(
        &self,
        profile: GrantProfile,
        payload: GrantRecordPayload,
    ) -> Result<GrantRecord, GrantError> {
        mint_grant_record_with_profiles(
            self,
            profile,
            payload,
            SUPPORTED_GRANT_PROFILES,
            MINT_CURRENT_GRANT_PROFILES,
        )
    }

    /// Sign a grant set under `profile` over `records` at `seq`: stamp the
    /// profile's format version and the authority claim (this root's own SEC1
    /// key), enforce the sequence and record ceilings and grant-id uniqueness,
    /// and sign `profile.domain_label() || payload`.
    ///
    /// **Sequence discipline is the signer's: publish monotonically from 1** —
    /// the [`MeshRoot::sign_snapshot`] epoch rule, applied to the grant plane
    /// (ADR 0029 decision 4). The signing device owns the counter and signs
    /// `last_signed_seq + 1` against its own baseline, exactly as it owns
    /// `epoch` today; a caller-supplied `seq` is the software-root rig's
    /// affordance, not a licence to pick one. [`GRANT_SET_MAX_SEQ`] bounds the
    /// wire value but cannot prove this stateful rule; like every finite
    /// ceiling, its largest accepted value is terminal under
    /// install-iff-greater.
    ///
    /// `scope` is [`GrantSetPayload::scope_device_uuid`]: `None` for a
    /// fleet-wide set, `Some(device_uuid)` for a set complete for one seat only.
    /// `refresh_interval_secs` is the declared re-issue cadence, or `None` to
    /// leave staleness policy wholly local — see
    /// [`GrantSetPayload::refresh_interval_secs`].
    ///
    /// Records are carried as given: each already bears its own root signature,
    /// and this signature binds *which* records are current at this `seq`.
    pub fn sign_grant_set(
        &self,
        profile: GrantSetProfile,
        seq: u64,
        issued_at_unix: u64,
        scope: Option<&str>,
        refresh_interval_secs: Option<u64>,
        records: Vec<GrantRecord>,
    ) -> Result<GrantSet, GrantError> {
        sign_grant_set_with_profiles(
            self,
            profile,
            seq,
            issued_at_unix,
            scope,
            refresh_interval_secs,
            records,
            SUPPORTED_GRANT_SET_PROFILES,
            MINT_CURRENT_GRANT_SET_PROFILE,
        )
    }
}

fn mint_grant_record_with_profiles(
    root: &MeshRoot,
    profile: GrantProfile,
    mut payload: GrantRecordPayload,
    supported: &[GrantProfile],
    mint_current: &[GrantProfile],
) -> Result<GrantRecord, GrantError> {
    prepare_record_with_profiles(profile, &mut payload, supported, mint_current)?;
    let bytes = encoded_grant_record_payload(&payload);
    let root_sig = sign_grant_message(root, profile.signature_suite, profile.domain_label, &bytes);
    Ok(GrantRecord {
        payload: bytes,
        root_sig,
    })
}

#[allow(clippy::too_many_arguments)]
fn sign_grant_set_with_profiles(
    root: &MeshRoot,
    profile: GrantSetProfile,
    seq: u64,
    issued_at_unix: u64,
    scope: Option<&str>,
    refresh_interval_secs: Option<u64>,
    records: Vec<GrantRecord>,
    supported: &[GrantSetProfile],
    mint_current: GrantSetProfile,
) -> Result<GrantSet, GrantError> {
    ensure_mint_current_grant_set_profile_in(profile, supported, mint_current)?;
    let payload = GrantSetPayload {
        format_version: profile.format_version,
        seq,
        authority_key_sec1: root.root_public_sec1(),
        records,
        scope_device_uuid: scope.map(str::to_owned),
        issued_at_unix,
        refresh_interval_secs,
    };
    check_set_shape(&payload)?;
    let bytes = encoded_grant_set_payload(&payload);
    let root_sig = sign_grant_message(root, profile.signature_suite, profile.domain_label, &bytes);
    Ok(GrantSet {
        payload: bytes,
        root_sig,
    })
}

/// A set scope names a seat, so it carries the same canonical device-UUID
/// grammar the record's `seat_device_uuid` does (ADR 0030 decision 10; the
/// grammar subsumes the emptiness/length/scalar checks this held before —
/// decision 11). Shared by mint and verify because [`verify_grant_set`] does
/// NOT call [`check_set_shape`] — it re-implements its checks inline, so
/// anything added to one must be mirrored explicitly; keeping the rule inside
/// this one helper is what makes that mirror safe.
fn is_valid_scope(scope: &str) -> bool {
    crate::is_canonical_device_uuid(scope)
}

/// Present ⇒ nonzero: a zero refresh cadence declares every set stale at birth
/// — refused at the source rather than shipped as a puzzle (the `use_count`
/// precedent). Shared by mint and verify for the same reason [`is_valid_scope`]
/// is: [`verify_grant_set`] does NOT call [`check_set_shape`], so a rule that
/// lives in one helper is a rule the hand-written mirror cannot restate
/// differently.
fn is_valid_refresh_interval(value: Option<u64>) -> bool {
    value != Some(0)
}

/// Shape-check a set payload **at mint**: the nonzero sequence range, the
/// record ceiling, the scope string, the refresh cadence, and grant-id
/// uniqueness.
///
/// The uniqueness rule is deliberately asymmetric with verify. A duplicate id
/// can only come from a signer bug — the set is root-signed, so nobody else can
/// inject one — and catching it here stops the bug at the composer, for free,
/// before a ceremony. Refusing it at *verify* would be a different and much
/// worse trade: a seat that cannot install any new set can no longer receive
/// revocations, so one assembler bug would freeze the fleet's authorization
/// state. Verify therefore drops the ambiguous records and installs the rest.
fn check_set_shape(payload: &GrantSetPayload) -> Result<(), GrantError> {
    if payload.seq == 0 {
        return Err(GrantError::Malformed);
    }
    if payload.seq > GRANT_SET_MAX_SEQ {
        return Err(GrantError::SeqExceedsMax);
    }
    if payload.records.len() > GRANT_SET_MAX_RECORDS {
        return Err(GrantError::TooManyRecords);
    }
    if let Some(scope) = &payload.scope_device_uuid
        && !is_valid_scope(scope)
    {
        return Err(GrantError::Malformed);
    }
    if !is_valid_refresh_interval(payload.refresh_interval_secs) {
        return Err(GrantError::ZeroRefreshInterval);
    }
    if !duplicated_ids(&payload.records).is_empty() {
        return Err(GrantError::DuplicateGrantId);
    }
    Ok(())
}

/// Build the canonical, ready-to-sign SIGNING BYTES for an EXTERNAL grant-record
/// signer — the phone's Secure Enclave, through the ceremony rail. The mint's
/// stamping and validation with the signature factored out, so the trust logic
/// stays here and only the signature happens on the device (the
/// [`crate::external_cert_signing_bytes`] idiom).
///
/// Returns the profile suite's exact message to sign; for every v1 profile this
/// is `domain_label || payload_bytes` for P-256/ECDSA with a 64-byte `r||s`
/// signature. Reattach with [`assemble_grant_record`]. Over the same payload
/// this and [`MeshRoot::mint_grant_record`] produce
/// **byte-identical** signing bytes — the load-bearing cross-language contract
/// the committed vectors pin.
pub fn grant_record_signing_bytes(
    profile: GrantProfile,
    payload: GrantRecordPayload,
) -> Result<Vec<u8>, GrantError> {
    grant_record_signing_bytes_with_profiles(
        profile,
        payload,
        SUPPORTED_GRANT_PROFILES,
        MINT_CURRENT_GRANT_PROFILES,
    )
}

fn grant_record_signing_bytes_with_profiles(
    profile: GrantProfile,
    mut payload: GrantRecordPayload,
    supported: &[GrantProfile],
    mint_current: &[GrantProfile],
) -> Result<Vec<u8>, GrantError> {
    prepare_record_with_profiles(profile, &mut payload, supported, mint_current)?;
    Ok(grant_signing_message(
        profile.signature_suite,
        profile.domain_label,
        &encoded_grant_record_payload(&payload),
    ))
}

/// Assemble a [`GrantRecord`] from externally-produced parts: the exact bytes
/// [`grant_record_signing_bytes`] returned and the device's 64-byte `r||s`
/// signature over them.
///
/// Marshaling, not signature verification: the accepted profile's label is
/// stripped and its class/version are checked against the decoded payload so a
/// stale or cross-typed signer output fails here. Cryptographic and semantic
/// trust decisions remain in [`verify_grant_record`].
pub fn assemble_grant_record(
    profile: GrantProfile,
    signing_bytes: Vec<u8>,
    sig64: Vec<u8>,
) -> Result<GrantRecord, GrantError> {
    assemble_grant_record_with_profiles(profile, signing_bytes, sig64, SUPPORTED_GRANT_PROFILES)
}

// Deliberately does NOT run `scan_canonical_grant_wire`: these are bytes OUR
// signing-bytes seam produced and the device merely signed, so a scan here could
// only fire if the device corrupted them — in which case the signature fails at
// the first verify anyway. REVISIT when a FOREIGN encoder's output first
// enters this seam — a Swift/phone assembler CONSTRUCTING signing bytes
// rather than echoing ours (the A3 reference derivation exists, but it is
// test-side and never assembles through here): at that point assemble becomes
// the first ingress for a second implementation's bytes, and should gain the
// scan.
//
// The seam went LIVE at gortyn/1.1 Chunk E — ECHO-ONLY, so the trigger did
// not fire: the phone's grant path (ios/mesh-cert-ffi) marshals structured
// fields into `encode_binding` + `grant_record_signing_bytes` inside this
// crate and Swift signs the returned bytes opaquely; no second encoder's
// output enters here. The trigger above stays armed for a TRUE second
// encoder (one that constructs signing bytes off-crate).
fn assemble_grant_record_with_profiles(
    profile: GrantProfile,
    signing_bytes: Vec<u8>,
    sig64: Vec<u8>,
    supported: &[GrantProfile],
) -> Result<GrantRecord, GrantError> {
    if resolve_grant_profile_in(supported, profile.class, profile.format_version)? != profile {
        return Err(GrantError::ProfileMismatch);
    }
    let payload = signing_bytes
        .strip_prefix(profile.domain_label)
        .ok_or(GrantError::SigningBytesLabelMismatch)?
        .to_vec();
    let decoded =
        GrantRecordPayload::decode(payload.as_slice()).map_err(|_| GrantError::Malformed)?;
    if decoded.class != profile.class || decoded.format_version != profile.format_version {
        return Err(GrantError::ProfileMismatch);
    }
    Ok(GrantRecord {
        payload,
        root_sig: sig64,
    })
}

/// Build the canonical, ready-to-sign SIGNING BYTES for an EXTERNAL grant-set
/// signer — the ceremony's grant-set assembler. Stamps the version and the
/// authority claim from `root_pub_sec1` (the external signer's own public key:
/// the self-attestation contract — the signature MUST be by the key whose SEC1
/// bytes these are, or the set will not verify).
///
/// This is the surface the signing device drives, so it is where the sequence
/// rule bites: the device supplies `last_signed_seq + 1` from its own baseline
/// (see [`MeshRoot::sign_grant_set`]), and the nonzero
/// `1..=`[`GRANT_SET_MAX_SEQ`] wire range is enforced here as well as at
/// verify. The finite range is serialization hardening, not a substitute for
/// the stateful signer rule.
pub fn grant_set_signing_bytes(
    profile: GrantSetProfile,
    seq: u64,
    issued_at_unix: u64,
    scope: Option<&str>,
    refresh_interval_secs: Option<u64>,
    records: Vec<GrantRecord>,
    root_pub_sec1: &[u8],
) -> Result<Vec<u8>, GrantError> {
    grant_set_signing_bytes_with_profiles(
        profile,
        seq,
        issued_at_unix,
        scope,
        refresh_interval_secs,
        records,
        root_pub_sec1,
        SUPPORTED_GRANT_SET_PROFILES,
        MINT_CURRENT_GRANT_SET_PROFILE,
    )
}

#[allow(clippy::too_many_arguments)]
fn grant_set_signing_bytes_with_profiles(
    profile: GrantSetProfile,
    seq: u64,
    issued_at_unix: u64,
    scope: Option<&str>,
    refresh_interval_secs: Option<u64>,
    records: Vec<GrantRecord>,
    root_pub_sec1: &[u8],
    supported: &[GrantSetProfile],
    mint_current: GrantSetProfile,
) -> Result<Vec<u8>, GrantError> {
    ensure_mint_current_grant_set_profile_in(profile, supported, mint_current)?;
    if !valid_pub_sec1(root_pub_sec1) {
        return Err(GrantError::BadAuthorityKey);
    }
    let payload = GrantSetPayload {
        format_version: profile.format_version,
        seq,
        authority_key_sec1: root_pub_sec1.to_vec(),
        records,
        scope_device_uuid: scope.map(str::to_owned),
        issued_at_unix,
        refresh_interval_secs,
    };
    check_set_shape(&payload)?;
    Ok(grant_signing_message(
        profile.signature_suite,
        profile.domain_label,
        &encoded_grant_set_payload(&payload),
    ))
}

/// Assemble a [`GrantSet`] from externally-produced parts — the
/// [`assemble_grant_record`] contract, for the container.
pub fn assemble_grant_set(
    profile: GrantSetProfile,
    signing_bytes: Vec<u8>,
    sig64: Vec<u8>,
) -> Result<GrantSet, GrantError> {
    assemble_grant_set_with_profiles(profile, signing_bytes, sig64, SUPPORTED_GRANT_SET_PROFILES)
}

fn assemble_grant_set_with_profiles(
    profile: GrantSetProfile,
    signing_bytes: Vec<u8>,
    sig64: Vec<u8>,
    supported: &[GrantSetProfile],
) -> Result<GrantSet, GrantError> {
    if resolve_grant_set_profile_in(supported, profile.format_version)? != profile {
        return Err(GrantError::ProfileMismatch);
    }
    let payload = signing_bytes
        .strip_prefix(profile.domain_label)
        .ok_or(GrantError::SigningBytesLabelMismatch)?
        .to_vec();
    let decoded = GrantSetPayload::decode(payload.as_slice()).map_err(|_| GrantError::Malformed)?;
    if decoded.format_version != profile.format_version {
        return Err(GrantError::ProfileMismatch);
    }
    Ok(GrantSet {
        payload,
        root_sig: sig64,
    })
}

/// The result of a successful [`verify_grant_record`]: the verified payload,
/// exposed read-only. **No public constructor** — only verification builds one
/// (the [`crate::VerifiedEnvelope`] discipline), so holding a
/// `VerifiedGrantRecord` IS the evidence that the record's signature checked out
/// against the pinned root.
///
/// It is NOT evidence that the grant is currently valid: the time window and
/// the class binding are `proxenos-grants`' questions, asked at use time.
#[derive(Debug, Clone)]
pub struct VerifiedGrantRecord {
    profile: GrantProfile,
    payload: GrantRecordPayload,
}

impl VerifiedGrantRecord {
    /// The exact accepted class/version/signature-domain profile.
    pub fn profile(&self) -> GrantProfile {
        self.profile
    }

    /// The ledger key and revocation reference.
    pub fn grant_id(&self) -> &str {
        &self.payload.grant_id
    }

    /// The subject `UserId`.
    pub fn subject_user(&self) -> &str {
        &self.payload.subject_user
    }

    /// The seat scope — the `device_uuid` this grant is valid on.
    pub fn seat_device_uuid(&self) -> &str {
        &self.payload.seat_device_uuid
    }

    /// The capability class ([`GRANT_CLASS_SSH_ADMISSION`] and friends), always
    /// a known one: an unknown class never verifies.
    pub fn class(&self) -> u32 {
        self.payload.class
    }

    /// Narrow to a [`CurrentGrantRecord`] iff `now_unix` sits inside the
    /// validity window (`not_before ≤ now < expires_at`, the exclusive upper
    /// bound this crate uses everywhere).
    ///
    /// **This is the only way to reach the binding**, and that is deliberate.
    /// "Verified" means the signature is authentic, which is a permanent fact
    /// about the bytes; it does NOT mean the grant is live, which is a fact
    /// about the clock. Keeping the authorizing field behind this gate turns
    /// "forgot to check expiry" from a review catch into a compile error — the
    /// `CapabilityCheckPass`-has-no-public-constructor discipline
    /// (`proxenos-capabilities`) applied to the grant plane.
    pub fn valid_at(&self, now_unix: u64) -> Option<CurrentGrantRecord<'_>> {
        (now_unix >= self.payload.not_before_unix && now_unix < self.payload.expires_at_unix)
            .then_some(CurrentGrantRecord { record: self })
    }

    /// Validity lower bound (unix seconds, inclusive).
    pub fn not_before_unix(&self) -> u64 {
        self.payload.not_before_unix
    }

    /// Validity upper bound (unix seconds, exclusive).
    pub fn expires_at_unix(&self) -> u64 {
        self.payload.expires_at_unix
    }

    /// The use budget: `None` = unbounded within the window, `Some(n)` = a
    /// counted budget of `n ≥ 1` spent against the seat-local ledger.
    pub fn use_count(&self) -> Option<u32> {
        self.payload.use_count
    }

    /// Whether use requires a live human decision — see
    /// [`GrantRecordPayload::human_in_loop`]. Readable without the clock gate
    /// because a read surface must be able to show an operator *why* a grant
    /// never allows anything, even after it has expired.
    pub fn human_in_loop(&self) -> bool {
        self.payload.human_in_loop
    }
}

/// A [`VerifiedGrantRecord`] that was inside its validity window at a stated
/// instant — the only type that exposes the authorizing binding. Obtained from
/// [`VerifiedGrantRecord::valid_at`] and borrowed from it, so it cannot outlive
/// the verification it rests on.
///
/// Holding one means both halves are established: the signature is authentic
/// AND the grant was live at the instant the caller supplied. What it still does
/// NOT mean is that the binding covers the operation, that the seat scope
/// matches, or that a counted budget remains — those are `proxenos-grants`'
/// questions, and they compose on top of this.
#[derive(Debug, Clone, Copy)]
pub struct CurrentGrantRecord<'a> {
    record: &'a VerifiedGrantRecord,
}

impl CurrentGrantRecord<'_> {
    /// The exact accepted class/version/signature-domain profile.
    pub fn profile(&self) -> GrantProfile {
        self.record.profile
    }

    /// The class-specific binding bytes, for `proxenos-grants` to decode
    /// against its per-class codec.
    pub fn binding(&self) -> &[u8] {
        &self.record.payload.binding
    }

    /// The ledger key and revocation reference.
    pub fn grant_id(&self) -> &str {
        &self.record.payload.grant_id
    }

    /// The subject `UserId`.
    pub fn subject_user(&self) -> &str {
        &self.record.payload.subject_user
    }

    /// The seat scope this grant is valid on.
    pub fn seat_device_uuid(&self) -> &str {
        &self.record.payload.seat_device_uuid
    }

    /// The capability class.
    pub fn class(&self) -> u32 {
        self.record.payload.class
    }

    /// The use budget: `None` = unbounded within the window.
    pub fn use_count(&self) -> Option<u32> {
        self.record.payload.use_count
    }

    /// Whether use requires a live human decision — see
    /// [`GrantRecordPayload::human_in_loop`]. The verdict layer reads it only
    /// for a record whose binding covers the operation, after the class-window
    /// ceiling: a marked grant never authorizes on its own. Its shared verify
    /// path denies it with the named `prompt_unavailable` reason; only the
    /// seat's own local agent door can spend it, by an ask from a sandbox
    /// allowed to ask with an enrolled, user-verified factor — the use is
    /// spent BEFORE the sheet, answered or not, and a sign follows only the
    /// factor's approval (gortyn/phase-6).
    pub fn human_in_loop(&self) -> bool {
        self.record.payload.human_in_loop
    }

    /// Validity lower bound (unix seconds, inclusive).
    pub fn not_before_unix(&self) -> u64 {
        self.record.payload.not_before_unix
    }

    /// Validity upper bound (unix seconds, exclusive). Exposed here as well as
    /// on [`VerifiedGrantRecord`] because the enforcement layer compares the
    /// window against its own per-class ceiling — a policy bound well below
    /// this crate's FORMAT ceiling — and it holds only this type at that point.
    pub fn expires_at_unix(&self) -> u64 {
        self.record.payload.expires_at_unix
    }
}

/// The result of a successful [`verify_grant_set`]: the sequence and the
/// records that individually verified. **No public constructor.**
#[derive(Debug, Clone)]
pub struct VerifiedGrantSet {
    profile: GrantSetProfile,
    seq: u64,
    issued_at_unix: u64,
    refresh_interval_secs: Option<u64>,
    scope_device_uuid: Option<String>,
    records: Vec<VerifiedGrantRecord>,
    dropped_unverifiable: usize,
    dropped_duplicate_ids: Vec<String>,
    payload_sha256: [u8; 32],
}

impl VerifiedGrantSet {
    /// The exact accepted set-version/signature-domain profile.
    pub fn profile(&self) -> GrantSetProfile {
        self.profile
    }

    /// The authority-scoped monotonic sequence — what the consumer's
    /// install-iff-greater check keys on.
    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// When the authority composed this set (unix seconds) — the input to a
    /// seat-configured maximum-staleness check. `seq` orders sets; this dates
    /// them, and only this can distinguish "newest" from "frozen".
    pub fn issued_at_unix(&self) -> u64 {
        self.issued_at_unix
    }

    /// The signer-declared refresh cadence (seconds), or `None` if the
    /// authority declared nothing. Carried for the enforcement layer's
    /// `min(signer_declared, locally_configured)` — narrow-only; this crate
    /// only transports it. Nonzero when present: a zero never verifies.
    pub fn refresh_interval_secs(&self) -> Option<u64> {
        self.refresh_interval_secs
    }

    /// The seat this set is complete for, or `None` for a fleet-wide set.
    pub fn scope_device_uuid(&self) -> Option<&str> {
        self.scope_device_uuid.as_deref()
    }

    /// The records that verified. Records that failed their own signature or
    /// shape are absent — as are records whose wrapper was ambiguously
    /// encoded or whose wrapper body did not decode: they dropped, exactly
    /// as an invalid cert inside a valid snapshot does.
    pub fn records(&self) -> &[VerifiedGrantRecord] {
        &self.records
    }

    /// How many records were dropped for failing their own signature or shape,
    /// or for arriving in an ambiguously encoded [`GrantRecord`] wrapper, or
    /// in one whose body did not decode at all (the wire-view drop
    /// granularity). Dropping keeps one bad record from denying the whole
    /// fleet, but silence would leave an operator with a grant that never
    /// works and no signal — so the installer audits this rather than
    /// ignoring it.
    pub fn dropped_unverifiable(&self) -> usize {
        self.dropped_unverifiable
    }

    /// Grant ids that appeared more than once. **Every** copy was dropped: the
    /// id is the ledger key, so honouring either would make a budget mean
    /// whichever record decoded first. Non-empty here is a signer bug, and the
    /// installer surfaces it — but the set still installs, because refusing it
    /// outright would mean a composer bug could freeze revocation fleet-wide.
    pub fn dropped_duplicate_ids(&self) -> &[String] {
        &self.dropped_duplicate_ids
    }

    /// SHA-256 of the signed payload, without its wrapper: anybody can change the
    /// wrapper and leave the signature good. With [`Self::seq`] it tells whether two
    /// seats have the same set.
    pub fn payload_sha256(&self) -> [u8; 32] {
        self.payload_sha256
    }
}

/// Verify one grant record against the pinned `root_pub_sec1`, offline and
/// clock-free, in order:
///
/// 1. the pinned authority key parses ([`GrantError::BadAuthorityKey`]);
/// 2. the payload decodes ([`GrantError::Malformed`]);
/// 3. its version is known ([`GrantError::UnsupportedVersion`]), then its class
///    is known ([`GrantError::UnknownClass`]), then that exact pair is accepted
///    ([`GrantError::UnsupportedProfile`]); these gates precede signature
///    processing because the profile selects both label and signature suite;
/// 4. the signature is well-formed and verifies under that resolved profile;
/// 5. the payload bytes are canonically encoded
///    ([`GrantError::NonCanonicalWire`], via `scan_canonical_grant_wire`);
/// 6. the shape guards pass on the now-authenticated payload.
///
/// The signature is checked over the RECEIVED payload bytes exactly as carried
/// — never over a re-encoding of the decode — so an unknown payload field a
/// future signer signed verifies here and is semantically inert (see
/// [`GrantRecordPayload`]'s append-only rules). The binding plane's
/// re-encode-and-byte-compare regime still does NOT extend to this layer: step 5
/// refuses ambiguous *encodings* without refusing unknown *tags*, which is the
/// narrower rule that keeps the append-only path open.
///
/// The time window is deliberately NOT checked here — see the module docs.
pub fn verify_grant_record(
    record: &GrantRecord,
    root_pub_sec1: &[u8],
) -> Result<VerifiedGrantRecord, GrantError> {
    verify_grant_record_with_profiles(record, root_pub_sec1, SUPPORTED_GRANT_PROFILES)
}

fn verify_grant_record_with_profiles(
    record: &GrantRecord,
    root_pub_sec1: &[u8],
    profiles: &[GrantProfile],
) -> Result<VerifiedGrantRecord, GrantError> {
    let root = VerifyingKey::from_sec1_bytes(root_pub_sec1)
        .ok()
        .filter(|_| valid_pub_sec1(root_pub_sec1))
        .ok_or(GrantError::BadAuthorityKey)?;

    let payload =
        GrantRecordPayload::decode(record.payload.as_slice()).map_err(|_| GrantError::Malformed)?;
    let profile = resolve_grant_profile_in(profiles, payload.class, payload.format_version)?;

    verify_grant_signature(
        profile.signature_suite,
        profile.domain_label,
        &record.payload,
        &record.root_sig,
        &root,
    )?;

    // AFTER the signature, for the reason the scope gate in `verify_grant_set`
    // gives: an unsigned artifact must not steer which error a seat reports.
    // The profile gates precede the signature only because the profile SELECTS
    // the label it is checked under — a structural dependency this scan lacks.
    scan_canonical_grant_wire(&record.payload, GRANT_RECORD_WIRE_FIELDS)?;

    check_record_shape(&payload)?;
    Ok(VerifiedGrantRecord { profile, payload })
}

/// Verify a grant set against the pinned `root_pub_sec1`, offline and
/// clock-free. The signature is checked over the RECEIVED `set.payload` bytes
/// exactly as carried, never a re-encoding — the [`verify_grant_record`] rule,
/// at the container.
///
/// `seat_device_uuid` is the LOCAL seat's identity, checked against the set's
/// [`GrantSetPayload::scope_device_uuid`]. A fleet-wide set (no scope) is
/// accepted by every seat; a scoped set is accepted only by the seat it names.
///
/// Hard `Err` — the consumer MUST keep its currently-installed set, since
/// installing empty on tamper would hand a tamperer a fleet-wide
/// authorization-DoS lever — on: an undecodable CONTAINER (the set's own
/// fields; decoded through the wire view, so a nested record's bytes are
/// never what fails this), a non-canonical encoding of the SET's own bytes,
/// an unknown `format_version`, an authority claim that does not match the
/// pinned key byte-equal, a scope naming another seat, a bad outer signature,
/// a `seq` outside `1..=`[`GRANT_SET_MAX_SEQ`], a record count over the
/// ceiling (counted from the raw tag-4 occurrences, BEFORE any drop), or a
/// present-and-zero [`GrantSetPayload::refresh_interval_secs`].
///
/// **Records drop rather than failing the set**, in four cases, because a set
/// that cannot install is a set that cannot deliver revocations:
/// - individually-invalid records drop (the
///   [`crate::AuthorizedSet::from_snapshot`] cert discipline) — one
///   unverifiable record must not deny every other grant in the fleet;
/// - a record whose [`GrantRecord`] WRAPPER is ambiguously encoded drops (see
///   `scan_canonical_grant_set_wire`). Failing the set instead would strand the
///   seat on its previous set with the very grant the operator was revoking
///   still live — fail-open in the one direction that matters, since revocation
///   is by omission;
/// - a record whose wrapper body does not DECODE drops — same rationale, at
///   the decode layer. This is why verification reads the container through
///   `GrantSetPayloadWireV1` (private, this module) instead of prost's eager
///   recursive decode (the Sol post-cut review's finding 1; pinned by the
///   committed `grant-set-v1-with-undecodable-record` stem);
/// - **every copy** of a duplicated `grant_id` drops, since the id is the
///   ledger key and honouring either copy would make a budget ambiguous. Mint
///   refuses duplicates outright, so reaching this state means a signer bug;
///   the counts are reported for the installer to audit rather than swallowed.
///   Duplicate detection runs over the DECODED records only — a malformed
///   wrapper carries no id, so it can never drag a clean sibling down with it
///   ("drops exactly that record" means exactly that).
///
/// Rollback resistance is the **caller's** cross-set check on
/// [`VerifiedGrantSet::seq`]: install iff
/// `candidate.seq() > installed.seq()`. That check is what makes
/// revocation-by-omission irreversible. The signer independently owns the
/// stateful `+1` rule; verification cannot reconstruct that history from one
/// artifact.
pub fn verify_grant_set(
    set: &GrantSet,
    root_pub_sec1: &[u8],
    seat_device_uuid: &str,
) -> Result<VerifiedGrantSet, GrantError> {
    verify_grant_set_with_profiles(
        set,
        root_pub_sec1,
        seat_device_uuid,
        SUPPORTED_GRANT_SET_PROFILES,
        SUPPORTED_GRANT_PROFILES,
    )
}

/// What the root's signature alone says of a grant set
/// ([`grant_set_root_signature`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantSetRootSignature {
    /// The authority key the payload names. The signature verified under it.
    pub authority_key_sec1: Vec<u8>,
    /// The set's sequence.
    pub seq: u64,
    /// The seat the set is complete for, or `None` for a fleet-wide set.
    pub scope_device_uuid: Option<String>,
    /// As [`VerifiedGrantSet::payload_sha256`].
    pub payload_sha256: [u8; 32],
}

/// The root's signature over a grant set, under the key the payload names,
/// and nothing more: the payload's own fields decode, its version is one this
/// build implements, the named key is a key, and the signature verifies over
/// the received payload bytes. No pinned root, no seat and no record is
/// judged, and no clock is read.
///
/// [`verify_grant_set`] compares the named key with the pinned root BEFORE it
/// checks the signature, so through it a set of another root and a set whose
/// key bytes are damaged read the same (`AuthorityMismatch`). Here only a
/// signature that verifies names a root: the caller compares the returned key
/// with its own afterwards. A set that passes here is not thereby installable;
/// that stays [`verify_grant_set`]'s answer.
pub fn grant_set_root_signature(set: &GrantSet) -> Result<GrantSetRootSignature, GrantError> {
    let payload =
        GrantSetPayloadWireV1::decode(set.payload.as_slice()).map_err(|_| GrantError::Malformed)?;
    let profile =
        resolve_grant_set_profile_in(SUPPORTED_GRANT_SET_PROFILES, payload.format_version)?;
    let named = payload.authority_key_sec1.as_slice();
    let root = VerifyingKey::from_sec1_bytes(named)
        .ok()
        .filter(|_| valid_pub_sec1(named))
        .ok_or(GrantError::BadAuthorityKey)?;
    verify_grant_signature(
        profile.signature_suite,
        profile.domain_label,
        &set.payload,
        &set.root_sig,
        &root,
    )?;
    Ok(GrantSetRootSignature {
        authority_key_sec1: payload.authority_key_sec1,
        seq: payload.seq,
        scope_device_uuid: payload.scope_device_uuid,
        payload_sha256: Sha256::digest(&set.payload).into(),
    })
}

fn verify_grant_set_with_profiles(
    set: &GrantSet,
    root_pub_sec1: &[u8],
    seat_device_uuid: &str,
    set_profiles: &[GrantSetProfile],
    record_profiles: &[GrantProfile],
) -> Result<VerifiedGrantSet, GrantError> {
    let root = VerifyingKey::from_sec1_bytes(root_pub_sec1)
        .ok()
        .filter(|_| valid_pub_sec1(root_pub_sec1))
        .ok_or(GrantError::BadAuthorityKey)?;

    // The v1 wire view: tag 4 stays opaque here, so only the CONTAINER's own
    // fields can fail this decode — a nested record's bytes are judged
    // per-record below, at drop granularity.
    let payload =
        GrantSetPayloadWireV1::decode(set.payload.as_slice()).map_err(|_| GrantError::Malformed)?;
    let profile = resolve_grant_set_profile_in(set_profiles, payload.format_version)?;
    if payload.authority_key_sec1.as_slice() != root_pub_sec1 {
        return Err(GrantError::AuthorityMismatch);
    }

    verify_grant_signature(
        profile.signature_suite,
        profile.domain_label,
        &set.payload,
        &set.root_sig,
        &root,
    )?;

    // The SET's own framing hard-errors; an ambiguous nested wrapper does not —
    // it names a record to DROP below. A wrapper body spelling
    // `payload_A, payload_B, sig_A, sig_B` is tag order 1,1,2,2 (legal under the
    // ordering rule, caught only by the no-repeat rule) and hands two coherent,
    // validly root-signed records to two readers. Refusing the whole set over it
    // would leave the seat on its previous set — with the very grant the
    // operator was revoking still live, since revocation is by omission.
    let malformed_wrappers = scan_canonical_grant_set_wire(&set.payload)?;

    // The scope gate sits AFTER the signature: an unsigned artifact should not
    // be able to steer which error a seat reports, and the scope is only
    // meaningful once it is known to be the root's own statement.
    if let Some(scope) = &payload.scope_device_uuid {
        // Shape before comparison: a malformed scope that happens not to equal
        // this seat would otherwise report ScopeMismatch — "composed for
        // somebody else" — when the real fault is that no seat could ever
        // legitimately be named that.
        if !is_valid_scope(scope) {
            return Err(GrantError::Malformed);
        }
        if scope != seat_device_uuid {
            return Err(GrantError::ScopeMismatch);
        }
    }
    if payload.seq == 0 {
        return Err(GrantError::Malformed);
    }
    if payload.seq > GRANT_SET_MAX_SEQ {
        return Err(GrantError::SeqExceedsMax);
    }
    if payload.records.len() > GRANT_SET_MAX_RECORDS {
        return Err(GrantError::TooManyRecords);
    }
    if !is_valid_refresh_interval(payload.refresh_interval_secs) {
        return Err(GrantError::ZeroRefreshInterval);
    }

    // Per-record decode, AFTER every container gate (the ceiling above judged
    // the raw tag-4 count, before any drop). An ambiguous wrapper joins the
    // individually-unverifiable records — the bytes do not name one record,
    // so no reading of them is trustworthy, including the one prost happened
    // to produce — and an UNDECODABLE wrapper body drops the same way, which
    // is the reason for the wire-view decode above.
    let decoded: Vec<Option<GrantRecord>> = payload
        .records
        .iter()
        .enumerate()
        .map(|(index, bytes)| {
            if malformed_wrappers.contains(&index) {
                return None;
            }
            GrantRecord::decode(bytes.as_slice()).ok()
        })
        .collect();
    // Duplicate ids are judged over the DECODED records only: a malformed
    // wrapper carries no id, so it cannot drag a clean sibling down with it.
    let duplicated = duplicated_ids(decoded.iter().flatten());
    let mut dropped_unverifiable = 0usize;
    let mut records = Vec::with_capacity(decoded.len());
    for record in &decoded {
        let Some(record) = record else {
            dropped_unverifiable += 1;
            continue;
        };
        match verify_grant_record_with_profiles(record, root_pub_sec1, record_profiles) {
            Ok(verified) if duplicated.contains(verified.grant_id()) => {}
            Ok(verified) => records.push(verified),
            Err(_) => dropped_unverifiable += 1,
        }
    }

    Ok(VerifiedGrantSet {
        profile,
        seq: payload.seq,
        issued_at_unix: payload.issued_at_unix,
        refresh_interval_secs: payload.refresh_interval_secs,
        scope_device_uuid: payload.scope_device_uuid,
        records,
        dropped_unverifiable,
        dropped_duplicate_ids: duplicated.into_iter().collect(),
        payload_sha256: Sha256::digest(&set.payload).into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;
    const SUBJECT_USER: &str = "abcdef01-2345-4678-9abc-def012345678";
    // Canonical fixture UUIDs, the B1 convention: patterned literals with a
    // mnemonic tail naming the retired name-shaped fixture ("device-a"/"-b";
    // "zzz" is the ASCII-hex of its suffix). SEAT_A < SEAT_B < SEAT_Z in byte
    // order, matching the old names' order.
    const SEAT_A: &str = "00000000-0000-4000-8000-0000000000da";
    const SEAT_B: &str = "00000000-0000-4000-8000-0000000000db";
    const SEAT_Z: &str = "00000000-0000-4000-8000-0000007a7a7a";

    fn payload(class: u32) -> GrantRecordPayload {
        GrantRecordPayload {
            format_version: 0, // the mint stamps it
            grant_id: "grant-0001".into(),
            subject_user: SUBJECT_USER.into(),
            seat_device_uuid: SEAT_A.into(),
            class,
            binding: b"binding-bytes".to_vec(),
            not_before_unix: NOW,
            expires_at_unix: NOW + 3600,
            use_count: None,
            human_in_loop: false,
        }
    }

    fn profile_for_class(class: u32) -> GrantProfile {
        resolve_grant_profile(class, GRANT_FORMAT_VERSION_V1).unwrap_or(GrantProfile {
            class,
            format_version: GRANT_FORMAT_VERSION_V1,
            domain_label: GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1,
            signature_suite: GrantSignatureSuite::P256EcdsaSha256Fixed64,
        })
    }

    fn mint(root: &MeshRoot, payload: GrantRecordPayload) -> Result<GrantRecord, GrantError> {
        let profile = profile_for_class(payload.class);
        root.mint_grant_record(profile, payload)
    }

    fn record_signing_bytes(payload: GrantRecordPayload) -> Result<Vec<u8>, GrantError> {
        let profile = profile_for_class(payload.class);
        super::grant_record_signing_bytes(profile, payload)
    }

    /// Sign arbitrary payload bytes under an arbitrary label, bypassing the
    /// mint's stamping — the only way to build the malformed artifacts the
    /// refusal matrix needs.
    fn sign_raw(root: &MeshRoot, label: &[u8], payload_bytes: &[u8]) -> Vec<u8> {
        let sig: Signature = root.signing.sign(&crate::labeled(label, payload_bytes));
        sig.to_bytes().to_vec()
    }

    #[test]
    fn mint_and_verify_round_trips_every_class() {
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();
        for class in [
            GRANT_CLASS_SSH_ADMISSION,
            GRANT_CLASS_SSH_SIGNING,
            GRANT_CLASS_INFERENCE_EGRESS,
            GRANT_CLASS_PRIVILEGED_COMMAND,
        ] {
            let record = mint(&root, payload(class)).expect("mint");
            let verified = verify_grant_record(&record, &pk).expect("verify");
            assert_eq!(verified.class(), class);
            assert_eq!(verified.grant_id(), "grant-0001");
            assert_eq!(verified.subject_user(), SUBJECT_USER);
            assert_eq!(verified.seat_device_uuid(), SEAT_A);
            assert_eq!(verified.use_count(), None);
            assert_eq!(verified.not_before_unix(), NOW);
            assert_eq!(verified.expires_at_unix(), NOW + 3600);
            // The binding is only reachable through the clock gate.
            let current = verified.valid_at(NOW).expect("inside the window");
            assert_eq!(current.binding(), b"binding-bytes");
            assert_eq!(current.grant_id(), "grant-0001");
            assert_eq!(current.subject_user(), SUBJECT_USER);
            assert_eq!(current.seat_device_uuid(), SEAT_A);
            assert_eq!(current.class(), class);
            assert_eq!(current.use_count(), None);
            assert_eq!(current.not_before_unix(), NOW);
            assert_eq!(current.expires_at_unix(), NOW + 3600);
        }

        // A counted record separates the use-count accessor from every
        // constant stub: None above kills the Some(_) stubs, this the None.
        let mut counted = payload(GRANT_CLASS_SSH_ADMISSION);
        counted.use_count = Some(5);
        let verified =
            verify_grant_record(&mint(&root, counted).expect("mint"), &pk).expect("verify");
        assert_eq!(
            verified
                .valid_at(NOW)
                .expect("inside the window")
                .use_count(),
            Some(5)
        );
    }

    #[test]
    fn profile_accessors_report_the_field_not_a_constant() {
        // Every production profile is v1, so only a synthetic v2 pair can
        // tell the format_version accessors from a constant-1 stub.
        const RECORD_V2: GrantProfile = GrantProfile {
            class: GRANT_CLASS_SSH_SIGNING,
            format_version: 2,
            domain_label: b"proxenos-grant-ssh-signing-v2\0",
            signature_suite: GrantSignatureSuite::P256EcdsaSha256Fixed64,
        };
        const SET_V2: GrantSetProfile = GrantSetProfile {
            format_version: 2,
            domain_label: b"proxenos-grant-set-v2\0",
            signature_suite: GrantSignatureSuite::P256EcdsaSha256Fixed64,
        };
        assert_eq!(RECORD_V2.format_version(), 2);
        assert_eq!(SET_V2.format_version(), 2);
    }

    #[test]
    fn reason_strings_are_the_frozen_vocabulary() {
        // Append-only: a new failure mode adds a variant + string; an existing
        // pairing is never renamed (the audit/deny vocabulary depends on it).
        //
        // Exhaustive BY CONSTRUCTION: the inner match has no wildcard, so a new
        // variant fails to compile until it is pinned here. The previous
        // pair-list shape could not do that — it asserted only about the
        // variants somebody remembered to list, which is exactly the defect
        // `proxenos-grants`'s twin (`deny_reason_strings_are_the_frozen_vocabulary`)
        // already fixed after one shipped unpinned.
        let pinned = |err: &GrantError| -> &'static str {
            match err {
                GrantError::UnsupportedVersion => "unsupported_version",
                GrantError::UnsupportedProfile => "unsupported_profile",
                GrantError::Malformed => "malformed",
                GrantError::UnknownClass => "unknown_class",
                GrantError::ProfileMismatch => "profile_mismatch",
                GrantError::ProfileNotMintCurrent => "profile_not_mint_current",
                GrantError::BadAuthorityKey => "bad_authority_key",
                GrantError::AuthorityMismatch => "authority_mismatch",
                GrantError::ScopeMismatch => "scope_mismatch",
                GrantError::BadSignatureEncoding => "bad_signature_encoding",
                GrantError::BadSignature => "bad_signature",
                GrantError::ZeroUseCount => "zero_use_count",
                GrantError::ValidityWindowExceedsMax => "validity_window_exceeds_max",
                GrantError::TooManyRecords => "too_many_records",
                GrantError::DuplicateGrantId => "duplicate_grant_id",
                GrantError::SigningBytesLabelMismatch => "signing_bytes_label_mismatch",
                GrantError::SeqExceedsMax => "seq_exceeds_max",
                GrantError::ZeroRefreshInterval => "zero_refresh_interval",
                GrantError::NonCanonicalWire => "non_canonical_wire",
            }
        };
        for err in GrantError::ALL {
            assert_eq!(err.reason(), pinned(&err));
        }
    }

    #[test]
    fn unknown_class_refuses_by_name_before_the_signature() {
        // The class SELECTS the label a signature is checked under, so the
        // class gate must precede the signature check or an unknown class
        // surfaces as an unexplained bad signature. The signature here is
        // well-formed (borrowed from a real mint), so a signature-first
        // implementation would answer BadSignature and fail this test.
        let root = MeshRoot::generate();
        let real = root
            .mint_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                payload(GRANT_CLASS_SSH_ADMISSION),
            )
            .expect("mint");
        let mut unknown = payload(GRANT_CLASS_SSH_ADMISSION);
        unknown.format_version = GRANT_FORMAT_VERSION_V1;
        unknown.class = 99;
        let record = GrantRecord {
            payload: unknown.encode_to_vec(),
            root_sig: real.root_sig,
        };
        assert_eq!(
            verify_grant_record(&record, &root.root_public_sec1()).unwrap_err(),
            GrantError::UnknownClass
        );
    }

    #[test]
    fn version_gate_precedes_the_signature() {
        // A correctly-signed record of an unknown version must refuse BY NAME.
        let root = MeshRoot::generate();
        let mut future = payload(GRANT_CLASS_SSH_ADMISSION);
        future.format_version = GRANT_FORMAT_VERSION_V1 + 1;
        let bytes = future.encode_to_vec();
        let record = GrantRecord {
            root_sig: sign_raw(&root, GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1, &bytes),
            payload: bytes,
        };
        assert_eq!(
            verify_grant_record(&record, &root.root_public_sec1()).unwrap_err(),
            GrantError::UnsupportedVersion
        );
    }

    #[test]
    fn set_version_gate_precedes_the_signature() {
        // The set gate has the same ordering contract as the record gate. The
        // all-zero signature is not a valid P-256 signature, so reaching either
        // signature parsing or verification would return a different error.
        let root = MeshRoot::generate();
        let payload = GrantSetPayload {
            format_version: GRANT_SET_FORMAT_VERSION_V1 + 1,
            seq: 1,
            authority_key_sec1: root.root_public_sec1(),
            records: vec![],
            scope_device_uuid: None,
            issued_at_unix: NOW,
            refresh_interval_secs: None,
        };
        let set = GrantSet {
            payload: payload.encode_to_vec(),
            root_sig: vec![0; 64],
        };
        assert_eq!(
            verify_grant_set(&set, &root.root_public_sec1(), SEAT_A).unwrap_err(),
            GrantError::UnsupportedVersion
        );
    }

    #[test]
    fn class_cannot_be_swapped_after_signing() {
        // The class lives inside the signed payload, so re-labelling a record
        // as another class invalidates the signature. Cross-class replay is
        // impossible even before the per-class labels are considered.
        let root = MeshRoot::generate();
        let record = root
            .mint_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                payload(GRANT_CLASS_SSH_ADMISSION),
            )
            .expect("mint");
        let mut decoded = GrantRecordPayload::decode(record.payload.as_slice()).expect("decode");
        decoded.class = GRANT_CLASS_SSH_SIGNING;
        let swapped = GrantRecord {
            payload: decoded.encode_to_vec(),
            root_sig: record.root_sig,
        };
        assert_eq!(
            verify_grant_record(&swapped, &root.root_public_sec1()).unwrap_err(),
            GrantError::BadSignature
        );
    }

    #[test]
    fn a_record_signed_under_the_wrong_class_label_never_verifies() {
        // The per-class label is load-bearing on its own: sign a well-formed
        // ssh-signing payload under the ssh-admission label and it must fail.
        let root = MeshRoot::generate();
        let mut p = payload(GRANT_CLASS_SSH_SIGNING);
        p.format_version = GRANT_FORMAT_VERSION_V1;
        let bytes = p.encode_to_vec();
        let record = GrantRecord {
            root_sig: sign_raw(&root, GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1, &bytes),
            payload: bytes,
        };
        assert_eq!(
            verify_grant_record(&record, &root.root_public_sec1()).unwrap_err(),
            GrantError::BadSignature
        );
    }

    #[test]
    fn tampering_and_wrong_root_are_refused() {
        let root = MeshRoot::generate();
        let other = MeshRoot::generate();
        let record = root
            .mint_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                payload(GRANT_CLASS_SSH_ADMISSION),
            )
            .expect("mint");
        assert_eq!(
            verify_grant_record(&record, &other.root_public_sec1()).unwrap_err(),
            GrantError::BadSignature
        );

        let mut tampered = record.clone();
        let mut decoded = GrantRecordPayload::decode(tampered.payload.as_slice()).expect("decode");
        decoded.seat_device_uuid = SEAT_B.into();
        tampered.payload = decoded.encode_to_vec();
        assert_eq!(
            verify_grant_record(&tampered, &root.root_public_sec1()).unwrap_err(),
            GrantError::BadSignature
        );

        let mut short_sig = record.clone();
        short_sig.root_sig.truncate(10);
        assert_eq!(
            verify_grant_record(&short_sig, &root.root_public_sec1()).unwrap_err(),
            GrantError::BadSignatureEncoding
        );
    }

    #[test]
    fn mint_refuses_what_a_well_behaved_signer_never_emits() {
        let root = MeshRoot::generate();

        let mut unknown_class = payload(GRANT_CLASS_SSH_ADMISSION);
        unknown_class.class = 77;
        assert_eq!(mint(&root, unknown_class), Err(GrantError::UnknownClass));

        let mut zero_uses = payload(GRANT_CLASS_SSH_ADMISSION);
        zero_uses.use_count = Some(0);
        assert_eq!(mint(&root, zero_uses), Err(GrantError::ZeroUseCount));

        let mut inverted = payload(GRANT_CLASS_SSH_ADMISSION);
        inverted.expires_at_unix = inverted.not_before_unix - 1;
        assert_eq!(mint(&root, inverted), Err(GrantError::Malformed));

        let mut empty_window = payload(GRANT_CLASS_SSH_ADMISSION);
        empty_window.expires_at_unix = empty_window.not_before_unix;
        assert_eq!(mint(&root, empty_window), Err(GrantError::Malformed));

        let mut too_long = payload(GRANT_CLASS_SSH_ADMISSION);
        too_long.expires_at_unix = too_long.not_before_unix + GRANT_MAX_VALIDITY_SECS + 1;
        assert_eq!(
            mint(&root, too_long),
            Err(GrantError::ValidityWindowExceedsMax)
        );

        let mut fat_binding = payload(GRANT_CLASS_SSH_ADMISSION);
        fat_binding.binding = vec![0u8; GRANT_MAX_BINDING_BYTES + 1];
        assert_eq!(mint(&root, fat_binding), Err(GrantError::Malformed));

        for mutate in [
            (|p: &mut GrantRecordPayload| p.grant_id = String::new())
                as fn(&mut GrantRecordPayload),
            |p: &mut GrantRecordPayload| p.subject_user = String::new(),
            |p: &mut GrantRecordPayload| p.seat_device_uuid = String::new(),
            |p: &mut GrantRecordPayload| p.grant_id = "x".repeat(GRANT_MAX_ID_BYTES + 1),
        ] {
            let mut bad = payload(GRANT_CLASS_SSH_ADMISSION);
            mutate(&mut bad);
            assert_eq!(mint(&root, bad), Err(GrantError::Malformed));
        }
    }

    #[test]
    fn approval_visible_identifiers_have_one_canonical_wire_form() {
        let root = MeshRoot::generate();

        for invalid in [
            "grant\u{200b}-0001",
            "gránt-0001",
            "Grant-0001",
            "grant_0001",
            "-grant-0001",
            "grant-0001-",
            "grant--0001",
        ] {
            let mut bad = payload(GRANT_CLASS_SSH_ADMISSION);
            bad.grant_id = invalid.into();
            assert_eq!(
                mint(&root, bad),
                Err(GrantError::Malformed),
                "grant id {invalid:?} must be refused"
            );
        }

        // Both edges of the documented id grammar remain useful: a one-byte
        // id and the storage ceiling itself are legal.
        for valid in ["g".to_owned(), "x".repeat(GRANT_MAX_ID_BYTES)] {
            let mut good = payload(GRANT_CLASS_SSH_ADMISSION);
            good.grant_id = valid;
            mint(&root, good).expect("canonical grant id");
        }

        for invalid in [
            "user-a",
            "abcdef01234546789abcdef012345678",
            "abcdef0-12345-4678-9abc-def012345678",
            "ABCDEF01-2345-4678-9ABC-DEF012345678",
            "abcdef01-2345-4678-9abc-def012345678 ",
        ] {
            let mut bad = payload(GRANT_CLASS_SSH_ADMISSION);
            bad.subject_user = invalid.into();
            assert_eq!(
                mint(&root, bad),
                Err(GrantError::Malformed),
                "subject user {invalid:?} must be refused"
            );
        }

        // The seat carries the same canonical-UUID grammar (ADR 0030
        // decision 10), so the same non-canonical spellings refuse there too:
        // name-shaped, compact, mis-grouped, uppercase, trailing space.
        for invalid in [
            "seat-a",
            "000000000000400080000000000000da",
            "0000000-00000-4000-8000-0000000000da",
            "00000000-0000-4000-8000-0000000000DA",
            "00000000-0000-4000-8000-0000000000da ",
        ] {
            let mut bad = payload(GRANT_CLASS_SSH_ADMISSION);
            bad.seat_device_uuid = invalid.into();
            assert_eq!(
                mint(&root, bad),
                Err(GrantError::Malformed),
                "seat {invalid:?} must be refused"
            );
        }
    }

    // The frozen scalar table's pin lives in tests/format_freeze_table.rs
    // (`the_frozen_scalar_rule_matches_the_committed_ucd_fixture_exactly`):
    // every Unicode scalar is compared against the committed UCD-derived
    // fixture, so both interior misclassification and range damage fail — an
    // endpoints-only pin here let either survive.

    #[test]
    fn seat_identifiers_cannot_lie_on_the_approval_line() {
        // The seat name is what an approval screen renders as the thing being
        // authorized. The dialer and requester sets inside bindings already
        // refuse these; leaving the record's own copy exempt made the rule
        // incoherent across the four device_uuid positions.
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();

        let unrenderable = [
            "odin\u{202e}dev", // right-to-left override
            "odin\u{200b}dev", // zero-width space
            "odin\u{00ad}dev", // soft hyphen
            "odin\u{feff}dev", // BOM
            "odin\ndev",
            "odin\u{2028}dev",
        ];

        for bad in unrenderable {
            // (a) refused at mint …
            let mut p = payload(GRANT_CLASS_SSH_ADMISSION);
            p.seat_device_uuid = bad.into();
            assert_eq!(
                mint(&root, p),
                Err(GrantError::Malformed),
                "seat {bad:?} must be refused at mint"
            );

            // (b) … and independently at VERIFY, from raw root-signed bytes that
            // never passed the mint guard — the external-signer path.
            let mut raw = payload(GRANT_CLASS_SSH_ADMISSION);
            raw.format_version = GRANT_FORMAT_VERSION_V1;
            raw.seat_device_uuid = bad.into();
            let bytes = raw.encode_to_vec();
            let record = GrantRecord {
                root_sig: sign_raw(&root, GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1, &bytes),
                payload: bytes,
            };
            assert_eq!(
                verify_grant_record(&record, &pk).unwrap_err(),
                GrantError::Malformed,
                "seat {bad:?} must be refused at verify"
            );

            // (c) the set scope carries the same rule, at mint …
            assert_eq!(
                root.sign_grant_set(GRANT_SET_PROFILE_V1, 1, NOW, Some(bad), None, vec![]),
                Err(GrantError::Malformed),
                "scope {bad:?} must be refused at mint"
            );

            // (d) … and at verify, which does NOT call check_set_shape and so
            // must mirror it explicitly. Reported as Malformed rather than
            // ScopeMismatch: the fault is that no seat could be named this.
            let payload_bytes = GrantSetPayload {
                format_version: GRANT_SET_FORMAT_VERSION_V1,
                seq: 1,
                authority_key_sec1: pk.clone(),
                records: vec![],
                scope_device_uuid: Some(bad.to_owned()),
                issued_at_unix: NOW,
                refresh_interval_secs: None,
            }
            .encode_to_vec();
            let set = GrantSet {
                root_sig: sign_raw(&root, GRANT_SET_DOMAIN_LABEL_V1, &payload_bytes),
                payload: payload_bytes,
            };
            // The local seat is a DIFFERENT, valid name on purpose. Passing
            // `bad` here too would make this pass under either ordering — the
            // scope would equal the seat, so ScopeMismatch could not fire and
            // both orders reach Malformed. With a distinct seat, swapping the
            // two checks yields ScopeMismatch and this fails, which is the
            // whole claim: shape is judged before the comparison.
            assert_eq!(
                verify_grant_set(&set, &pk, SEAT_A).unwrap_err(),
                GrantError::Malformed,
                "scope {bad:?} must be refused BEFORE the ScopeMismatch comparison"
            );
        }
    }

    #[test]
    fn the_uuid_grammar_closes_the_confusable_class_the_scalar_rule_left_open() {
        // Until ADR 0030, these five were deliberately pinned LEGAL: the
        // frozen scalar rule rejects only invisibles — spaces, mixed case,
        // and every visible script passed it, so a Cyrillic homoglyph was
        // indistinguishable from its Latin twin on an approval line. That
        // scope statement about the scalar rule stays true (the rule is
        // frozen); what changed is that seat and scope now carry the
        // canonical device-UUID grammar (decision 11), under which none of
        // these can be spelled at all — the confusable class is closed
        // structurally, not by enumerating lookalikes.
        let root = MeshRoot::generate();
        for confusable in [
            "odin dev",
            "ODIN-DEV",
            "\u{043e}din-dev", // Cyrillic 'о' — renders as "odin-dev"
            "オーディン",
            "odin.dev_1",
        ] {
            let mut p = payload(GRANT_CLASS_SSH_ADMISSION);
            p.seat_device_uuid = confusable.into();
            assert_eq!(
                mint(&root, p),
                Err(GrantError::Malformed),
                "seat {confusable:?} must refuse on shape"
            );
            assert_eq!(
                root.sign_grant_set(GRANT_SET_PROFILE_V1, 1, NOW, Some(confusable), None, vec![]),
                Err(GrantError::Malformed),
                "scope {confusable:?} must refuse on shape"
            );
        }
    }

    #[test]
    fn a_scalar_legal_name_shaped_identifier_refuses_as_seat_and_scope() {
        // "odin-dev" passes the frozen scalar rule, the emptiness check, and
        // the length ceiling — under the pre-ADR-0030 rules it was a legal
        // seat. It is also literally a retired identifier: the epoch-18
        // transition ceremony tombstoned it. The UUID grammar refuses it at
        // both record positions, mint and verify alike; the binding
        // dialer/requester twins are pinned in proxenos-grants'
        // binding_table. Decision 11's subsumption claim, pinned.
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();
        let retired = "odin-dev";

        // Seat, at mint …
        let mut p = payload(GRANT_CLASS_SSH_ADMISSION);
        p.seat_device_uuid = retired.into();
        assert_eq!(mint(&root, p), Err(GrantError::Malformed));

        // … and at verify, from raw root-signed bytes that never saw the mint.
        let mut raw = payload(GRANT_CLASS_SSH_ADMISSION);
        raw.format_version = GRANT_FORMAT_VERSION_V1;
        raw.seat_device_uuid = retired.into();
        let bytes = raw.encode_to_vec();
        let record = GrantRecord {
            root_sig: sign_raw(&root, GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1, &bytes),
            payload: bytes,
        };
        assert_eq!(
            verify_grant_record(&record, &pk).unwrap_err(),
            GrantError::Malformed
        );

        // Scope, at mint …
        assert_eq!(
            root.sign_grant_set(GRANT_SET_PROFILE_V1, 1, NOW, Some(retired), None, vec![]),
            Err(GrantError::Malformed)
        );

        // … and at verify — the inline mirror, not check_set_shape.
        let payload_bytes = GrantSetPayload {
            format_version: GRANT_SET_FORMAT_VERSION_V1,
            seq: 1,
            authority_key_sec1: pk.clone(),
            records: vec![],
            scope_device_uuid: Some(retired.to_owned()),
            issued_at_unix: NOW,
            refresh_interval_secs: None,
        }
        .encode_to_vec();
        let set = GrantSet {
            root_sig: sign_raw(&root, GRANT_SET_DOMAIN_LABEL_V1, &payload_bytes),
            payload: payload_bytes,
        };
        assert_eq!(
            verify_grant_set(&set, &pk, SEAT_A).unwrap_err(),
            GrantError::Malformed
        );
    }

    #[test]
    fn verify_re_enforces_the_shape_guards_a_mint_would_have_refused() {
        // A signer that skipped the mint (external seam misuse, or a future
        // buggy signer) must not get a shape past the verifier.
        let root = MeshRoot::generate();
        let mut zero_uses = payload(GRANT_CLASS_SSH_ADMISSION);
        zero_uses.format_version = GRANT_FORMAT_VERSION_V1;
        zero_uses.use_count = Some(0);
        let bytes = zero_uses.encode_to_vec();
        let record = GrantRecord {
            root_sig: sign_raw(&root, GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1, &bytes),
            payload: bytes,
        };
        assert_eq!(
            verify_grant_record(&record, &root.root_public_sec1()).unwrap_err(),
            GrantError::ZeroUseCount
        );

        for mutate in [
            (|p: &mut GrantRecordPayload| p.grant_id = "grant\u{200b}-0001".into())
                as fn(&mut GrantRecordPayload),
            |p: &mut GrantRecordPayload| {
                p.subject_user = "ABCDEF01-2345-4678-9ABC-DEF012345678".into();
            },
        ] {
            let mut malformed = payload(GRANT_CLASS_SSH_ADMISSION);
            malformed.format_version = GRANT_FORMAT_VERSION_V1;
            mutate(&mut malformed);
            let bytes = malformed.encode_to_vec();
            let record = GrantRecord {
                root_sig: sign_raw(&root, GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1, &bytes),
                payload: bytes,
            };
            assert_eq!(
                verify_grant_record(&record, &root.root_public_sec1()).unwrap_err(),
                GrantError::Malformed
            );
        }
    }

    #[test]
    fn verification_is_clock_free_by_design() {
        // A long-expired record still VERIFIES: the signature is a fact, the
        // time window is a use-time question proxenos-grants asks. A set
        // installed at T legitimately outlives grants inside it, so folding the
        // clock in here would make installation order decide authorization.
        let root = MeshRoot::generate();
        let mut ancient = payload(GRANT_CLASS_SSH_ADMISSION);
        ancient.not_before_unix = 1;
        ancient.expires_at_unix = 2;
        let record = mint(&root, ancient).expect("mint");
        let verified = verify_grant_record(&record, &root.root_public_sec1()).expect("verify");
        assert_eq!(verified.not_before_unix(), 1);
        assert_eq!(verified.expires_at_unix(), 2);
    }

    #[test]
    fn a_bad_authority_key_is_refused_before_anything_else() {
        let root = MeshRoot::generate();
        let record = root
            .mint_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                payload(GRANT_CLASS_SSH_ADMISSION),
            )
            .expect("mint");
        assert_eq!(
            verify_grant_record(&record, b"not-a-key").unwrap_err(),
            GrantError::BadAuthorityKey
        );
    }

    #[test]
    fn set_round_trips_and_carries_its_sequence() {
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();
        let a = root
            .mint_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                payload(GRANT_CLASS_SSH_ADMISSION),
            )
            .expect("mint");
        let mut second = payload(GRANT_CLASS_INFERENCE_EGRESS);
        second.grant_id = "grant-0002".into();
        second.use_count = Some(5);
        let b = mint(&root, second).expect("mint");

        let set = root
            .sign_grant_set(GRANT_SET_PROFILE_V1, 7, NOW, None, None, vec![a, b])
            .expect("sign set");
        let verified = verify_grant_set(&set, &pk, SEAT_A).expect("verify set");
        assert_eq!(verified.seq(), 7);
        assert_eq!(verified.records().len(), 2);
        assert_eq!(verified.records()[1].use_count(), Some(5));
        let hash: [u8; 32] = Sha256::digest(&set.payload).into();
        assert_eq!(verified.payload_sha256(), hash);
    }

    #[test]
    fn set_refuses_a_foreign_authority_and_a_tampered_signature() {
        let root = MeshRoot::generate();
        let other = MeshRoot::generate();
        let set = root
            .sign_grant_set(GRANT_SET_PROFILE_V1, 1, NOW, None, None, vec![])
            .expect("sign set");
        // Signed by `root`, verified against `other`: the authority claim is
        // checked byte-equal first, so this refuses by name rather than as a
        // bad signature.
        assert_eq!(
            verify_grant_set(&set, &other.root_public_sec1(), SEAT_A).unwrap_err(),
            GrantError::AuthorityMismatch
        );

        let mut tampered = set.clone();
        let mut decoded = GrantSetPayload::decode(tampered.payload.as_slice()).expect("decode");
        decoded.seq = 99;
        tampered.payload = decoded.encode_to_vec();
        assert_eq!(
            verify_grant_set(&tampered, &root.root_public_sec1(), SEAT_A).unwrap_err(),
            GrantError::BadSignature
        );
    }

    /// Only a signature that verifies names a root. A set whose key bytes
    /// were exchanged for another root's reads `AuthorityMismatch` through
    /// [`verify_grant_set`], as a set that the other root signed would; here
    /// it is a bad signature, and the other root's own set is that root's.
    #[test]
    fn the_root_signature_of_a_set_names_a_root_only_when_it_verifies() {
        let root = MeshRoot::generate();
        let other = MeshRoot::generate();
        let sign = |by: &MeshRoot| {
            by.sign_grant_set(GRANT_SET_PROFILE_V1, 7, NOW, Some(SEAT_A), None, vec![])
                .expect("sign set")
        };
        let set = sign(&root);
        let signed = grant_set_root_signature(&set).expect("the root's own set");
        assert_eq!(signed.authority_key_sec1, root.root_public_sec1());
        assert_eq!(signed.seq, 7);
        assert_eq!(signed.scope_device_uuid.as_deref(), Some(SEAT_A));
        assert_eq!(
            grant_set_root_signature(&sign(&other))
                .expect("the other root's own set")
                .authority_key_sec1,
            other.root_public_sec1()
        );

        let changed = |change: &dyn Fn(&mut GrantSetPayload)| {
            let mut set = set.clone();
            let mut payload = GrantSetPayload::decode(set.payload.as_slice()).expect("decode");
            change(&mut payload);
            set.payload = payload.encode_to_vec();
            set
        };
        let renamed = changed(&|p| p.authority_key_sec1 = other.root_public_sec1());
        assert_eq!(
            verify_grant_set(&renamed, &root.root_public_sec1(), SEAT_A).unwrap_err(),
            GrantError::AuthorityMismatch,
            "the control: the pinned verifier cannot tell this from another root's set"
        );
        assert_eq!(
            grant_set_root_signature(&renamed).unwrap_err(),
            GrantError::BadSignature
        );
        assert_eq!(
            grant_set_root_signature(&changed(&|p| p.seq = 8)).unwrap_err(),
            GrantError::BadSignature
        );
        assert_eq!(
            grant_set_root_signature(&changed(&|p| p.scope_device_uuid = None)).unwrap_err(),
            GrantError::BadSignature
        );
        assert_eq!(
            grant_set_root_signature(&changed(&|p| p.authority_key_sec1 = b"not-a-key".to_vec()))
                .unwrap_err(),
            GrantError::BadAuthorityKey
        );
        assert_eq!(
            grant_set_root_signature(&changed(&|p| p.format_version += 1)).unwrap_err(),
            GrantError::UnsupportedVersion
        );
        let mut resigned = set.clone();
        resigned.root_sig[10] ^= 1;
        assert!(grant_set_root_signature(&resigned).is_err());
        let mut cut = set.clone();
        cut.payload.truncate(cut.payload.len() - 1);
        assert!(grant_set_root_signature(&cut).is_err());
    }

    #[test]
    fn set_drops_individually_invalid_records_but_keeps_the_rest() {
        // The snapshot's cert discipline: one unverifiable record must not deny
        // every other grant in the fleet.
        let root = MeshRoot::generate();
        let other = MeshRoot::generate();
        let good = root
            .mint_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                payload(GRANT_CLASS_SSH_ADMISSION),
            )
            .expect("mint");
        let mut foreign_payload = payload(GRANT_CLASS_SSH_ADMISSION);
        foreign_payload.grant_id = "grant-foreign".into();
        let foreign = mint(&other, foreign_payload).expect("mint");

        let set = root
            .sign_grant_set(
                GRANT_SET_PROFILE_V1,
                1,
                NOW,
                None,
                None,
                vec![good, foreign],
            )
            .expect("sign set");
        let verified =
            verify_grant_set(&set, &root.root_public_sec1(), SEAT_A).expect("verify set");
        assert_eq!(verified.records().len(), 1);
        assert_eq!(verified.records()[0].grant_id(), "grant-0001");
    }

    #[test]
    fn set_refuses_a_duplicate_grant_id() {
        // The id is the ledger key; silently picking a winner would make a
        // budget mean whichever record the decoder happened to see first.
        let root = MeshRoot::generate();
        let a = root
            .mint_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                payload(GRANT_CLASS_SSH_ADMISSION),
            )
            .expect("mint");
        let b = root
            .mint_grant_record(
                GRANT_INFERENCE_EGRESS_PROFILE_V1,
                payload(GRANT_CLASS_INFERENCE_EGRESS),
            )
            .expect("mint");
        assert_eq!(
            root.sign_grant_set(GRANT_SET_PROFILE_V1, 1, NOW, None, None, vec![a, b]),
            Err(GrantError::DuplicateGrantId)
        );
    }

    /// prost key byte for field 5, length-delimited wire type: `(5 << 3) | 2`.
    const TAG5_LEN_KEY: u8 = 0x2A;

    /// A canonical device UUID's exact byte length.
    const DEVICE_UUID_WIRE_LEN: u8 = 0x24;

    /// prost key byte for field 6, varint wire type: `(6 << 3) | 0`.
    const TAG6_VARINT_KEY: u8 = 0x30;

    /// prost key byte for field 7, varint wire type: `(7 << 3) | 0`.
    const TAG7_VARINT_KEY: u8 = 0x38;

    #[test]
    fn the_set_scope_is_pinned_to_field_5_on_the_wire() {
        // Scope is a constraint, not merely distribution metadata. A set
        // scoped to A may still carry a valid record for B; B must refuse the
        // set at the outer scope gate rather than install and use that record.
        // If scope moved off tag 5, the literal read arm below would be dropped
        // as unknown, decode as fleet-wide, and the set would verify on B.
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();
        let mut for_b = payload(GRANT_CLASS_SSH_ADMISSION);
        for_b.seat_device_uuid = SEAT_B.into();
        let record_for_b = mint(&root, for_b).expect("mint");

        let mut scope_wire = vec![TAG5_LEN_KEY, DEVICE_UUID_WIRE_LEN];
        scope_wire.extend_from_slice(SEAT_A.as_bytes());
        assert_eq!(SEAT_A.len(), usize::from(DEVICE_UUID_WIRE_LEN));

        // Writing: the scoped-set builder must emit tag 5, length 0x24, then
        // the exact canonical UUID. issued_at=0 is omitted, making scope the
        // final field and the byte assertion unambiguous.
        let set = root
            .sign_grant_set(
                GRANT_SET_PROFILE_V1,
                1,
                0,
                Some(SEAT_A),
                None,
                vec![record_for_b.clone()],
            )
            .expect("mint");
        assert!(
            set.payload.ends_with(&scope_wire),
            "the scope must encode at field 5; payload = {:02x?}",
            set.payload
        );
        assert_eq!(
            verify_grant_set(&set, &pk, SEAT_B).unwrap_err(),
            GrantError::ScopeMismatch
        );

        // Reading: append literal tag-5 bytes to an otherwise fleet-wide set
        // and re-sign the received bytes. This arm is independent of the
        // struct's field annotation, so a renumbering cannot move both ends.
        let base = GrantSetPayload {
            format_version: GRANT_SET_FORMAT_VERSION_V1,
            seq: 2,
            authority_key_sec1: pk.clone(),
            records: vec![record_for_b],
            scope_device_uuid: None,
            issued_at_unix: 0,
            refresh_interval_secs: None,
        };
        let mut bytes = base.encode_to_vec();
        bytes.extend_from_slice(&scope_wire);
        let literal = GrantSet {
            root_sig: sign_raw(&root, GRANT_SET_DOMAIN_LABEL_V1, &bytes),
            payload: bytes,
        };
        assert_eq!(
            verify_grant_set(&literal, &pk, SEAT_B).unwrap_err(),
            GrantError::ScopeMismatch
        );
    }

    #[test]
    fn the_set_issue_time_is_pinned_to_field_6_on_the_wire() {
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();
        const ISSUED_AT_300: [u8; 3] = [TAG6_VARINT_KEY, 0xAC, 0x02];

        // Writing: 300 must appear as tag 6 followed by varint(300). With no
        // later non-default fields, these are the payload's final three bytes.
        let set = root
            .sign_grant_set(GRANT_SET_PROFILE_V1, 1, 300, None, None, vec![])
            .expect("mint");
        assert!(
            set.payload.ends_with(&ISSUED_AT_300),
            "issued_at must encode at field 6; payload = {:02x?}",
            set.payload
        );
        assert_eq!(
            verify_grant_set(&set, &pk, SEAT_A)
                .expect("verify")
                .issued_at_unix(),
            300
        );

        // Reading: start from the absent/default value and append literal
        // field-6 bytes. If the field moved, prost would discard these bytes
        // and the accessor would return zero instead of 300.
        let base = GrantSetPayload {
            format_version: GRANT_SET_FORMAT_VERSION_V1,
            seq: 2,
            authority_key_sec1: pk.clone(),
            records: vec![],
            scope_device_uuid: None,
            issued_at_unix: 0,
            refresh_interval_secs: None,
        };
        let mut bytes = base.encode_to_vec();
        bytes.extend_from_slice(&ISSUED_AT_300);
        let literal = GrantSet {
            root_sig: sign_raw(&root, GRANT_SET_DOMAIN_LABEL_V1, &bytes),
            payload: bytes,
        };
        assert_eq!(
            verify_grant_set(&literal, &pk, SEAT_A)
                .expect("literal field 6 must decode")
                .issued_at_unix(),
            300
        );
    }

    #[test]
    fn the_refresh_cadence_is_pinned_to_field_7_on_the_wire() {
        // Mint and verify share `GrantSetPayload`, so renumbering the field
        // stays invisible to every round-trip test — both ends move together
        // and the set still verifies. These arms read and write LITERAL wire
        // bytes, so the field NUMBER is pinned independently of the struct.
        //
        // This matters more than an ordinary tag pin because the field fails
        // OPEN: a verifier that does not recognise the cadence drops it as an
        // unknown field and falls back to local config alone, which is the
        // widening direction. Hence the pre-A3 freeze.
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();

        // Writing: 300 must appear as 0x38 || varint(300) = 0x38 0xAC 0x02.
        let set = root
            .sign_grant_set(GRANT_SET_PROFILE_V1, 1, NOW, None, Some(300), vec![])
            .expect("mint");
        assert!(
            set.payload
                .windows(3)
                .any(|w| w == [TAG7_VARINT_KEY, 0xAC, 0x02]),
            "the cadence must encode at field 7; payload = {:02x?}",
            set.payload
        );
        assert_eq!(
            verify_grant_set(&set, &pk, SEAT_A)
                .expect("verify")
                .refresh_interval_secs(),
            Some(300)
        );

        // Reading: bytes that spell field 7 = 0 must hit the zero-cadence
        // refusal. If the field moved, prost would tolerate these as an
        // unknown field and the set would VERIFY — which is exactly what
        // makes this arm discriminate.
        let base = GrantSetPayload {
            format_version: GRANT_SET_FORMAT_VERSION_V1,
            seq: 1,
            authority_key_sec1: pk.clone(),
            records: vec![],
            scope_device_uuid: None,
            issued_at_unix: NOW,
            refresh_interval_secs: None,
        };
        let mut bytes = base.encode_to_vec();
        bytes.extend_from_slice(&[TAG7_VARINT_KEY, 0x00]);
        let set = GrantSet {
            root_sig: sign_raw(&root, GRANT_SET_DOMAIN_LABEL_V1, &bytes),
            payload: bytes,
        };
        assert_eq!(
            verify_grant_set(&set, &pk, SEAT_A).unwrap_err(),
            GrantError::ZeroRefreshInterval
        );
    }

    #[test]
    fn the_human_in_loop_mark_is_pinned_to_field_10_on_the_wire() {
        // Same blind spot as the refresh cadence, same consequence: this is a
        // CONSTRAINT field, so a renumbering fails open — a verifier that does
        // not recognise it reads the proto3 default (false) and enforces no
        // human-in-loop requirement at all. Round-trip tests cannot see that,
        // because mint and verify move together.
        //
        // prost key byte for field 10, varint wire type: (10 << 3) | 0 = 0x50.
        const TAG10_VARINT_KEY: u8 = 0x50;
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();

        let mut marked = payload(GRANT_CLASS_PRIVILEGED_COMMAND);
        marked.human_in_loop = true;
        let record = mint(&root, marked).expect("mint");
        assert!(
            record
                .payload
                .windows(2)
                .any(|w| w == [TAG10_VARINT_KEY, 0x01]),
            "the mark must encode at field 10; payload = {:02x?}",
            record.payload
        );
        assert!(
            verify_grant_record(&record, &pk)
                .expect("verify")
                .human_in_loop()
        );

        // And the default is genuinely absent from the wire — which is why a
        // golden vector built with the mark unset would pin nothing here.
        let unmarked = root
            .mint_grant_record(
                GRANT_PRIVILEGED_COMMAND_PROFILE_V1,
                payload(GRANT_CLASS_PRIVILEGED_COMMAND),
            )
            .expect("mint");
        assert!(
            !unmarked.payload.contains(&TAG10_VARINT_KEY),
            "a false bool must not appear on the wire"
        );
    }

    #[test]
    fn the_use_budget_is_pinned_to_field_9_on_the_wire() {
        // The third field with this blind spot, and the one the A3 required
        // list had missed. `use_count` fails OPEN in the widest sense of the
        // three: a verifier that does not recognise it decodes `None`, and
        // `None` means "unbounded uses within the window", so a renumbering
        // turns every counted grant — the inference-egress budget, the
        // count-of-1 admission grant — into a standing one, with the
        // seat-local ledger never consulted at all.
        //
        // prost key byte for field 9, varint wire type: (9 << 3) | 0 = 0x48.
        const TAG9_VARINT_KEY: u8 = 0x48;
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();

        // Writing: 3 must appear as 0x48 || varint(3).
        let mut counted = payload(GRANT_CLASS_SSH_ADMISSION);
        counted.use_count = Some(3);
        let record = mint(&root, counted).expect("mint");
        assert!(
            record
                .payload
                .windows(2)
                .any(|w| w == [TAG9_VARINT_KEY, 0x03]),
            "the budget must encode at field 9; payload = {:02x?}",
            record.payload
        );
        assert_eq!(
            verify_grant_record(&record, &pk)
                .expect("verify")
                .use_count(),
            Some(3)
        );

        // Reading: bytes that spell field 9 = 0 must hit the zero-budget
        // refusal. If the field moved, prost would tolerate these as an
        // unknown field and the record would verify as UNBOUNDED — which is
        // exactly what makes this arm discriminate.
        let unbounded = root
            .mint_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                payload(GRANT_CLASS_SSH_ADMISSION),
            )
            .expect("mint");
        let mut bytes = unbounded.payload.clone();
        bytes.extend_from_slice(&[TAG9_VARINT_KEY, 0x00]);
        let spliced = GrantRecord {
            root_sig: sign_raw(&root, GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1, &bytes),
            payload: bytes,
        };
        assert_eq!(
            verify_grant_record(&spliced, &pk).unwrap_err(),
            GrantError::ZeroUseCount
        );

        // And an absent budget is genuinely absent from the wire — the reason
        // the A3 record vector must be minted with a PRESENT `use_count`. A
        // vector built from the `None` default pins nothing here, exactly as a
        // false-valued `human_in_loop` pins nothing at field 10.
        assert!(
            !unbounded.payload.contains(&TAG9_VARINT_KEY),
            "an absent budget must not appear on the wire"
        );
    }

    #[test]
    fn unknown_outer_tags_are_tolerated_not_refused() {
        // Forward compatibility is a property of the OUTER envelope only, and
        // it holds for a structural reason worth stating: the signature covers
        // the PAYLOAD bytes, so an unknown field beside the payload cannot
        // change what was signed. An unknown field INSIDE the payload is a
        // different matter — it changes the signed bytes and therefore fails
        // the signature, which is why this tolerance is safe rather than lax.
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();

        // Field 15, varint wire type: (15 << 3) | 0 = 0x78.
        const UNKNOWN_TAG: [u8; 2] = [0x78, 0x01];

        let record = root
            .mint_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                payload(GRANT_CLASS_SSH_ADMISSION),
            )
            .expect("mint");
        let mut record_bytes = record.encode_to_vec();
        record_bytes.extend_from_slice(&UNKNOWN_TAG);
        let reparsed = GrantRecord::decode(record_bytes.as_slice()).expect("outer decode");
        assert_eq!(
            verify_grant_record(&reparsed, &pk)
                .expect("an unknown outer field must not refuse the record")
                .grant_id(),
            "grant-0001"
        );

        let set = root
            .sign_grant_set(GRANT_SET_PROFILE_V1, 1, NOW, None, None, vec![record])
            .expect("mint");
        let mut set_bytes = set.encode_to_vec();
        set_bytes.extend_from_slice(&UNKNOWN_TAG);
        let reparsed = GrantSet::decode(set_bytes.as_slice()).expect("outer decode");
        assert_eq!(
            verify_grant_set(&reparsed, &pk, SEAT_A)
                .expect("an unknown outer field must not refuse the set")
                .records()
                .len(),
            1
        );

        // The contrast, stated as a test: the same bytes appended INSIDE the
        // signed payload break the signature.
        let mut tampered = set;
        tampered.payload.extend_from_slice(&UNKNOWN_TAG);
        assert_eq!(
            verify_grant_set(&tampered, &pk, SEAT_A).unwrap_err(),
            GrantError::BadSignature
        );
    }

    #[test]
    fn a_resigned_unknown_payload_field_verifies_with_known_field_semantics() {
        // The POSITIVE half of the payload compatibility rule, and the pin
        // that keeps the verifiers verifying the RECEIVED payload bytes. A
        // future signer appends a field this verifier does not know and signs
        // the NEW bytes; verification must accept, with semantics equal to the
        // known-field decode — the signature covers exactly what was signed,
        // and prost's permissive decode makes the addition inert — or the
        // append-only evolution the payload docs promise does not exist.
        //
        // Two canonicalizing refactors would kill it while every round-trip
        // test stays green: a verifier that re-encodes the decoded payload and
        // checks the signature over its own canonicalization (which also
        // silently ACCEPTS the unsigned in-payload append the contrast arm
        // above refuses), and a verifier that refuses received bytes carrying
        // an unknown TAG (the binding plane's deliberate rule, which must NOT
        // extend out here).
        //
        // The wire scan added at the ADR 0029 decision-1 amendment
        // (2026-08-13) is deliberately NOT either of those. It refuses
        // ambiguous ENCODINGS — non-minimal varints, repeated or out-of-order
        // known tags, groups — while leaving unknown tags every latitude,
        // including repeating. This test is its upper bound, and
        // `unknown_tags_keep_every_latitude_the_adr_ratified` is the tripwire
        // that turns red if the no-repeat rule is ever widened to unknown tags.
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();

        // Field 1000, wire type 2: key = (1000 << 3) | 2 = 8002 = varint
        // [0xC2, 0x3E], then a 3-byte body. Deliberately far above the real
        // payload tags (record ends at 10, set at 7) so legitimate format
        // growth never collides with what this test appends.
        const UNKNOWN_PAYLOAD_FIELD: [u8; 6] = [0xC2, 0x3E, 0x03, 0xAA, 0xBB, 0xCC];

        let original = root
            .mint_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                payload(GRANT_CLASS_SSH_ADMISSION),
            )
            .expect("mint");
        let mut appended = original.payload.clone();
        appended.extend_from_slice(&UNKNOWN_PAYLOAD_FIELD);
        let record = GrantRecord {
            root_sig: sign_raw(&root, GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1, &appended),
            payload: appended,
        };

        let verified = verify_grant_record(&record, &pk)
            .expect("a signature-covered unknown payload field must verify");
        assert_eq!(verified.grant_id(), "grant-0001");
        // "Semantically inert" made exact: the decode EQUALS the known-field
        // decode, field for field.
        assert_eq!(
            GrantRecordPayload::decode(record.payload.as_slice()).expect("decode"),
            GrantRecordPayload::decode(original.payload.as_slice()).expect("decode"),
        );

        // The set twin, with the unknown-field record NESTED inside: a
        // record-only canonicalizing refactor would drop that record SILENTLY
        // on the set path (records drop rather than failing the set), which is
        // why the installs-and-counts assertion lives here beside the loud
        // record arm above.
        let set = root
            .sign_grant_set(GRANT_SET_PROFILE_V1, 1, NOW, None, Some(300), vec![record])
            .expect("mint");
        let mut set_appended = set.payload.clone();
        set_appended.extend_from_slice(&UNKNOWN_PAYLOAD_FIELD);
        let resigned = GrantSet {
            root_sig: sign_raw(&root, GRANT_SET_DOMAIN_LABEL_V1, &set_appended),
            payload: set_appended,
        };

        let verified = verify_grant_set(&resigned, &pk, SEAT_A)
            .expect("a signature-covered unknown set-payload field must verify");
        assert_eq!(
            verified.records().len(),
            1,
            "the nested unknown-field record must INSTALL, not drop"
        );
        assert_eq!(verified.seq(), 1);
        assert_eq!(verified.refresh_interval_secs(), Some(300));
        assert_eq!(
            GrantSetPayload::decode(resigned.payload.as_slice()).expect("decode"),
            GrantSetPayload::decode(set.payload.as_slice()).expect("decode"),
        );
    }

    #[test]
    fn the_wire_view_stays_in_lockstep_with_the_set_payload() {
        // GrantSetPayloadWireV1 is the v1 profile's verify-side wire view of
        // GrantSetPayload — tag-for-tag identical, records opaque. If the two
        // ever disagree on a tag, type, or optionality, this round trip
        // breaks: the canonical encode must decode through the view and
        // re-encode byte-identically, field for field.
        let root = MeshRoot::generate();
        let record = mint(&root, payload(GRANT_CLASS_SSH_ADMISSION)).expect("mint");
        let canonical = GrantSetPayload {
            format_version: GRANT_SET_FORMAT_VERSION_V1,
            seq: 7,
            authority_key_sec1: root.root_public_sec1(),
            records: vec![record.clone()],
            scope_device_uuid: Some(SEAT_A.to_string()),
            issued_at_unix: NOW,
            refresh_interval_secs: Some(300),
        };
        let bytes = encoded_grant_set_payload(&canonical);
        let view = GrantSetPayloadWireV1::decode(bytes.as_slice()).expect("view decode");
        assert_eq!(
            view.encode_to_vec(),
            bytes,
            "the view re-encodes byte-identically"
        );
        assert_eq!(view.format_version, canonical.format_version);
        assert_eq!(view.seq, canonical.seq);
        assert_eq!(view.authority_key_sec1, canonical.authority_key_sec1);
        assert_eq!(view.records, vec![record.encode_to_vec()]);
        assert_eq!(view.scope_device_uuid, canonical.scope_device_uuid);
        assert_eq!(view.issued_at_unix, canonical.issued_at_unix);
        assert_eq!(view.refresh_interval_secs, canonical.refresh_interval_secs);
    }

    #[test]
    fn an_undecodable_record_wrapper_drops_without_failing_the_set() {
        // The Sol post-cut review's finding 1, in-code: prost decodes nested
        // messages eagerly, so a verifier decoding the container through
        // GrantSetPayload fails a WHOLE validly-signed set as Malformed when
        // one well-framed tag-4 field carries a truncated record body — the
        // opposite of the manifest's drop granularity, and a revocation-
        // delivery failure (the set that cannot install cannot revoke). The
        // wire-view decode makes that record drop instead. The committed
        // grant-set-v1-with-undecodable-record stem executes the same
        // contract from frozen artifacts, malformed wrapper BETWEEN two
        // valid records so index bookkeeping is proven to resume.
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();
        let a = mint(&root, payload(GRANT_CLASS_SSH_ADMISSION)).expect("mint");
        let mut second = payload(GRANT_CLASS_SSH_SIGNING);
        second.grant_id = "grant-0002".into();
        let b = mint(&root, second).expect("mint");

        // A well-framed wrapper whose BODY is truncated: inner tag 1 claims
        // five bytes, one present.
        let bad_wrapper = vec![0x0A, 0x05, 0x78];
        let wire = GrantSetPayloadWireV1 {
            format_version: GRANT_SET_FORMAT_VERSION_V1,
            seq: 1,
            authority_key_sec1: pk.clone(),
            records: vec![a.encode_to_vec(), bad_wrapper, b.encode_to_vec()],
            scope_device_uuid: None,
            issued_at_unix: NOW,
            refresh_interval_secs: None,
        };
        let bytes = wire.encode_to_vec();

        // The hazard the wire view escapes: the eager recursive decode fails
        // the whole payload.
        assert!(
            GrantSetPayload::decode(bytes.as_slice()).is_err(),
            "prost's recursive decode fails the whole container"
        );

        let set = GrantSet {
            root_sig: sign_raw(&root, GRANT_SET_DOMAIN_LABEL_V1, &bytes),
            payload: bytes,
        };
        let verified = verify_grant_set(&set, &pk, SEAT_A).expect("the set installs");
        assert_eq!(
            verified
                .records()
                .iter()
                .map(|r| r.grant_id())
                .collect::<Vec<_>>(),
            ["grant-0001", "grant-0002"],
            "both valid siblings retained, order preserved across the drop"
        );
        assert_eq!(
            verified.dropped_unverifiable(),
            1,
            "the undecodable wrapper drops"
        );
        assert!(
            verified.dropped_duplicate_ids().is_empty(),
            "a malformed wrapper carries no id and poisons nothing"
        );
    }

    #[test]
    fn a_second_set_profile_requires_wire_view_dispatch() {
        // THE TRIPWIRE (the Sol post-cut review, round 2): verification
        // decodes EVERY accepted set profile through GrantSetPayloadWireV1 —
        // the v1 wire view — before profile resolution, and the set scan
        // always walks the v1 field table. That is sound while v1 is the
        // only accepted set profile (an unknown version still refuses at
        // resolution before any mis-mapped field is used), and WRONG the day
        // a second profile with a different layout registers. Registering
        // one therefore requires wire-view/scan-table dispatch by profile
        // first; this test is what makes that duty structural instead of
        // remembered. Synthetic v2 profiles in sibling tests deliberately
        // retain the v1 layout and rehearse registry/signature evolution
        // only.
        assert_eq!(
            SUPPORTED_GRANT_SET_PROFILES,
            &[GRANT_SET_PROFILE_V1],
            "a second accepted set profile needs per-profile wire-view and \
             scan-table dispatch in verify_grant_set_with_profiles before it \
             may register — see GrantSetPayloadWireV1's docs"
        );
        assert_eq!(MINT_CURRENT_GRANT_SET_PROFILE, GRANT_SET_PROFILE_V1);
    }

    #[test]
    fn the_record_ceiling_judges_the_raw_count_before_any_drop() {
        // The newly load-bearing ordering (the Sol post-cut review, round
        // 2): the record-count ceiling fires on the RAW tag-4 count, before
        // malformed wrappers are dropped — a set over the ceiling refuses
        // TooManyRecords even when dropping its malformed wrappers would
        // bring it back under. The reverse order would let an oversized,
        // mostly-garbage set install.
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();
        let wire = GrantSetPayloadWireV1 {
            format_version: GRANT_SET_FORMAT_VERSION_V1,
            seq: 1,
            authority_key_sec1: pk.clone(),
            records: vec![vec![0x0A, 0x05, 0x78]; GRANT_SET_MAX_RECORDS + 1],
            scope_device_uuid: None,
            issued_at_unix: NOW,
            refresh_interval_secs: None,
        };
        let bytes = wire.encode_to_vec();
        let set = GrantSet {
            root_sig: sign_raw(&root, GRANT_SET_DOMAIN_LABEL_V1, &bytes),
            payload: bytes,
        };
        assert_eq!(
            verify_grant_set(&set, &pk, SEAT_A).unwrap_err(),
            GrantError::TooManyRecords,
            "the raw count refuses before any malformed wrapper is dropped"
        );
    }

    // ---- the canonical wire scan -------------------------------------------
    //
    // Every arm RE-SIGNS after mutating, or it would pass for the wrong reason
    // (`BadSignature`), and asserts the DIVERGENCE it refuses — prost's reading
    // of the hostile bytes, beside the refusal — so the test documents why the
    // encoding is ambiguous rather than merely that we say no.

    /// A minimal varint, for building hostile fields by hand.
    fn varint_bytes(mut value: u64) -> Vec<u8> {
        let mut out = Vec::new();
        while value >= 0x80 {
            out.push((value as u8) | 0x80);
            value >>= 7;
        }
        out.push(value as u8);
        out
    }

    /// A length-delimited field: key, minimal length, body.
    fn len_delim(tag: u32, body: &[u8]) -> Vec<u8> {
        let mut out = varint_bytes((u64::from(tag) << 3) | 2);
        out.extend_from_slice(&varint_bytes(body.len() as u64));
        out.extend_from_slice(body);
        out
    }

    /// `(tag, start, end)` per field of a CANONICAL payload, so a splice can be
    /// placed at an exact boundary without hard-coding offsets. Test-only; the
    /// production walker is [`scan_canonical_grant_wire`].
    fn field_spans(bytes: &[u8]) -> Vec<(u32, usize, usize)> {
        let mut out = Vec::new();
        let mut buf: &[u8] = bytes;
        while buf.has_remaining() {
            let start = bytes.len() - buf.remaining();
            let (tag, wire_type) = decode_key(&mut buf).expect("canonical test input");
            match wire_type {
                WireType::Varint => {
                    decode_varint(&mut buf).expect("varint");
                }
                WireType::LengthDelimited => {
                    let len = decode_varint(&mut buf).expect("length") as usize;
                    buf.advance(len);
                }
                WireType::SixtyFourBit => buf.advance(8),
                WireType::ThirtyTwoBit => buf.advance(4),
                WireType::StartGroup | WireType::EndGroup => panic!("no groups in test input"),
            }
            out.push((tag, start, bytes.len() - buf.remaining()));
        }
        out
    }

    fn span_of(bytes: &[u8], tag: u32) -> (usize, usize) {
        let (_, start, end) = *field_spans(bytes)
            .iter()
            .find(|(t, _, _)| *t == tag)
            .unwrap_or_else(|| panic!("tag {tag} must be present"));
        (start, end)
    }

    /// Re-sign mutated record bytes and verify them.
    fn verify_mutated_record(
        root: &MeshRoot,
        bytes: Vec<u8>,
    ) -> Result<VerifiedGrantRecord, GrantError> {
        let record = GrantRecord {
            root_sig: sign_raw(root, GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1, &bytes),
            payload: bytes,
        };
        verify_grant_record(&record, &root.root_public_sec1())
    }

    #[test]
    fn a_duplicated_non_repeated_tag_refuses_because_two_readers_disagree() {
        let root = MeshRoot::generate();
        let original = mint(&root, payload(GRANT_CLASS_SSH_ADMISSION)).expect("mint");

        // A second tag-4 (`seat_device_uuid`) naming SEAT_B, spliced IN-STREAM
        // right after the first, so tag order stays 4,4,5 — non-decreasing.
        // Only the no-repeat rule can fire here; the ordering rule cannot.
        let (_, end) = span_of(&original.payload, 4);
        let mut bytes = original.payload.clone();
        bytes.splice(end..end, len_delim(4, SEAT_B.as_bytes()));

        // The divergence, exactly: prost's string merge REPLACES, so these bytes
        // authorize SEAT_B while plainly containing SEAT_A first. A first-wins
        // reader authorizes SEAT_A. One signature, two seats.
        assert_eq!(
            GrantRecordPayload::decode(bytes.as_slice())
                .expect("decode")
                .seat_device_uuid,
            SEAT_B
        );

        assert_eq!(
            verify_mutated_record(&root, bytes).unwrap_err(),
            GrantError::NonCanonicalWire
        );
    }

    #[test]
    fn non_minimal_varints_refuse_in_every_position() {
        let root = MeshRoot::generate();
        let original = mint(&root, payload(GRANT_CLASS_SSH_ADMISSION)).expect("mint");
        let canonical = GrantRecordPayload::decode(original.payload.as_slice()).expect("decode");

        // The key: `08` (tag 1, varint) spelled as the overlong `88 00`.
        let mut key = original.payload.clone();
        key.splice(0..1, [0x88, 0x00]);
        assert_eq!(
            GrantRecordPayload::decode(key.as_slice()).expect("prost accepts — the hazard"),
            canonical,
            "an overlong key is a second spelling of the same message"
        );
        assert_eq!(
            verify_mutated_record(&root, key).unwrap_err(),
            GrantError::NonCanonicalWire
        );

        // The length prefix: tag 6's `0D` (13 binding bytes) as `8D 00`.
        let (start, _) = span_of(&original.payload, 6);
        let mut length = original.payload.clone();
        length.splice(start + 1..start + 2, [0x8D, 0x00]);
        assert_eq!(
            GrantRecordPayload::decode(length.as_slice()).expect("prost accepts — the hazard"),
            canonical
        );
        assert_eq!(
            verify_mutated_record(&root, length).unwrap_err(),
            GrantError::NonCanonicalWire
        );

        // The value: tag 1's `01` as `81 00`.
        let mut value = original.payload.clone();
        value.splice(1..2, [0x81, 0x00]);
        let decoded = GrantRecordPayload::decode(value.as_slice()).expect("prost accepts");
        assert_eq!(decoded.format_version, GRANT_FORMAT_VERSION_V1);
        assert_eq!(
            verify_mutated_record(&root, value).unwrap_err(),
            GrantError::NonCanonicalWire
        );
    }

    #[test]
    fn a_varint_outside_its_declared_type_refuses() {
        let root = MeshRoot::generate();
        let original = mint(&root, payload(GRANT_CLASS_SSH_ADMISSION)).expect("mint");

        // `class` as 0x1_0000_0001 — a MINIMAL five-byte varint, so the
        // minimality rule cannot catch it. prost's `uint32` arm is `value as
        // u32`, which truncates it to 1 and resolves the ssh-admission label
        // from bits no encoder intended.
        let (start, end) = span_of(&original.payload, 5);
        let mut class = original.payload.clone();
        // Key for tag 5, wire type 0 (varint).
        let mut field = varint_bytes(5 << 3);
        field.extend_from_slice(&varint_bytes(0x1_0000_0001));
        assert_eq!(field, [0x28, 0x81, 0x80, 0x80, 0x80, 0x10]);
        class.splice(start..end, field);
        assert_eq!(
            GrantRecordPayload::decode(class.as_slice())
                .expect("prost accepts — the hazard")
                .class,
            GRANT_CLASS_SSH_ADMISSION,
            "prost truncates the high bits away"
        );
        assert_eq!(
            verify_mutated_record(&root, class).unwrap_err(),
            GrantError::NonCanonicalWire
        );

        // `human_in_loop` as 2. prost's `bool` arm is `value != 0`, so `true`
        // would have 2^64-1 spellings inside an artifact a human approved.
        // Tag 10 is absent from the base payload (false is the default), and
        // appending after tag 8 keeps the order non-decreasing.
        let mut mark = original.payload.clone();
        mark.extend_from_slice(&[0x50, 0x02]);
        assert!(
            GrantRecordPayload::decode(mark.as_slice())
                .expect("prost accepts — the hazard")
                .human_in_loop
        );
        assert_eq!(
            verify_mutated_record(&root, mark).unwrap_err(),
            GrantError::NonCanonicalWire
        );
    }

    #[test]
    fn groups_are_not_a_grant_wire_grammar() {
        let root = MeshRoot::generate();
        let original = mint(&root, payload(GRANT_CLASS_SSH_ADMISSION)).expect("mint");

        // A well-formed empty group on unknown tag 15. prost's `skip_field`
        // implements the whole group grammar and silently drops it.
        let mut grouped = original.payload.clone();
        grouped.extend_from_slice(&[0x7B, 0x7C]);
        GrantRecordPayload::decode(grouped.as_slice()).expect("prost accepts — the hazard");
        assert_eq!(
            verify_mutated_record(&root, grouped).unwrap_err(),
            GrantError::NonCanonicalWire
        );

        // The contrast arm: a lone EndGroup is refused by prost itself, so it
        // never reaches the scan and surfaces as Malformed.
        let mut orphan = original.payload.clone();
        orphan.extend_from_slice(&[0x7C]);
        assert_eq!(
            verify_mutated_record(&root, orphan).unwrap_err(),
            GrantError::Malformed
        );
    }

    #[test]
    fn truncation_and_frame_overrun_refuse_without_panicking() {
        let root = MeshRoot::generate();
        let original = mint(&root, payload(GRANT_CLASS_SSH_ADMISSION)).expect("mint");

        // Each of these is caught by prost's own decode first, so the
        // production path reports Malformed. The scan is called DIRECTLY as
        // well, because its bounds checks are what keep a hostile length from
        // panicking a slice — and only the direct call proves they fire.
        let truncated = original.payload[..original.payload.len() - 1].to_vec();
        let mut overrun = original.payload.clone();
        let (start, _) = span_of(&original.payload, 6);
        overrun[start + 1] = 0x7F; // 127 binding bytes that are not there
        let mut partial_key = original.payload.clone();
        partial_key.push(0xC2); // a continuation byte with no successor

        for hostile in [truncated, overrun, partial_key] {
            assert_eq!(
                verify_mutated_record(&root, hostile.clone()).unwrap_err(),
                GrantError::Malformed,
                "prost's decode catches these before the scan"
            );
            assert_eq!(
                scan_canonical_grant_wire(&hostile, GRANT_RECORD_WIRE_FIELDS),
                Err(GrantError::NonCanonicalWire),
                "the scan refuses rather than panicking"
            );
        }

        // A known tag carrying the wrong wire type: tag 1 as length-delimited.
        let mut mistyped = original.payload.clone();
        mistyped.splice(0..2, [0x0A, 0x01, 0x01]);
        assert_eq!(
            scan_canonical_grant_wire(&mistyped, GRANT_RECORD_WIRE_FIELDS),
            Err(GrantError::NonCanonicalWire)
        );
    }

    #[test]
    fn unknown_tags_keep_every_latitude_the_adr_ratified() {
        let root = MeshRoot::generate();
        let original = mint(&root, payload(GRANT_CLASS_SSH_ADMISSION)).expect("mint");
        let canonical = GrantRecordPayload::decode(original.payload.as_slice()).expect("decode");

        // A future additive field may legitimately be `repeated`, and a v1
        // verifier cannot know which unknown tags are plural — so an unknown
        // tag must be allowed to repeat. This is the tripwire for ADR 0029
        // decision 1: applying the no-repeat rule to unknown tags breaks the
        // ratified evolution path, and turns this arm red.
        let mut repeated = original.payload.clone();
        for _ in 0..3 {
            repeated.extend_from_slice(&[0xC2, 0x3E, 0x03, 0xAA, 0xBB, 0xCC]);
        }
        let verified = verify_mutated_record(&root, repeated.clone())
            .expect("a repeated unknown tag must verify");
        assert_eq!(verified.grant_id(), "grant-0001");
        assert_eq!(
            GrantRecordPayload::decode(repeated.as_slice()).expect("decode"),
            canonical,
            "and stay semantically inert"
        );

        // All four legal wire types, so appending a plain uint64 stays possible.
        let mut typed = original.payload.clone();
        typed.extend_from_slice(&[0xC0, 0x3E, 0x2A]); // varint
        typed.extend_from_slice(&[0xC1, 0x3E, 1, 2, 3, 4, 5, 6, 7, 8]); // 64-bit
        typed.extend_from_slice(&[0xC2, 0x3E, 0x00]); // empty length-delimited
        typed.extend_from_slice(&[0xC5, 0x3E, 1, 2, 3, 4]); // 32-bit
        verify_mutated_record(&root, typed).expect("every legal wire type must verify");
    }

    #[test]
    fn fixed_width_fields_are_bounds_checked_at_the_exact_edge() {
        let root = MeshRoot::generate();
        let original = mint(&root, payload(GRANT_CLASS_SSH_ADMISSION)).expect("mint");

        // A 64-bit unknown field ending the buffer: remaining is exactly 8
        // at the bounds check — the one point separating `<` from `<=`.
        let mut sixty_four_last = original.payload.clone();
        sixty_four_last.extend_from_slice(&[0xC1, 0x3E, 1, 2, 3, 4, 5, 6, 7, 8]);
        scan_canonical_grant_wire(&sixty_four_last, GRANT_RECORD_WIRE_FIELDS)
            .expect("a 64-bit field ending the buffer is exactly in bounds");

        // Truncated fixed-width bodies must refuse rather than advance past
        // the end (an equality-shaped bound would panic in advance()).
        let mut sixty_four_short = original.payload.clone();
        sixty_four_short.extend_from_slice(&[0xC1, 0x3E, 1, 2, 3]);
        assert_eq!(
            scan_canonical_grant_wire(&sixty_four_short, GRANT_RECORD_WIRE_FIELDS),
            Err(GrantError::NonCanonicalWire)
        );
        let mut thirty_two_short = original.payload.clone();
        thirty_two_short.extend_from_slice(&[0xC5, 0x3E, 1, 2]);
        assert_eq!(
            scan_canonical_grant_wire(&thirty_two_short, GRANT_RECORD_WIRE_FIELDS),
            Err(GrantError::NonCanonicalWire)
        );

        // A 32-bit field mid-buffer: plenty remaining at its check, which an
        // inverted comparison would refuse.
        let mut thirty_two_mid = original.payload.clone();
        thirty_two_mid.extend_from_slice(&[0xC5, 0x3E, 1, 2, 3, 4]);
        thirty_two_mid.extend_from_slice(&[0xC8, 0x3E, 0x2A]);
        scan_canonical_grant_wire(&thirty_two_mid, GRANT_RECORD_WIRE_FIELDS)
            .expect("a mid-buffer 32-bit field is in bounds");
    }

    #[test]
    fn the_ordering_rule_refuses_an_out_of_order_unknown_tag() {
        // The honest cost of requiring non-decreasing tag order, as an
        // executable fact rather than a footnote: an unknown tag appended out
        // of position refuses, even though the same tag appended at the end
        // verifies (the arm above). Chosen deliberately — loosening this later
        // is an acceptance widening under the usual reader-first rollout, while
        // adding it later would arrive as a new profile per class.
        let root = MeshRoot::generate();
        let original = mint(&root, payload(GRANT_CLASS_SSH_ADMISSION)).expect("mint");

        let (_, end) = span_of(&original.payload, 7);
        let mut bytes = original.payload.clone();
        bytes.splice(end..end, [0xC2, 0x3E, 0x03, 0xAA, 0xBB, 0xCC]);
        GrantRecordPayload::decode(bytes.as_slice()).expect("prost accepts any order");
        assert_eq!(
            verify_mutated_record(&root, bytes).unwrap_err(),
            GrantError::NonCanonicalWire
        );
    }

    #[test]
    fn an_ambiguous_record_wrapper_drops_only_that_record() {
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();

        let named = |id: &str| {
            let mut p = payload(GRANT_CLASS_SSH_ADMISSION);
            p.grant_id = id.into();
            mint(&root, p).expect("mint")
        };
        let revoked = named("grant-revoked");
        let current = named("grant-current");
        let survivor = named("grant-survivor");

        // The GrantRecord wrapper spelled `payload, payload, sig, sig` — tag
        // order 1,1,2,2, which is non-decreasing and therefore LEGAL under the
        // ordering rule. Only the no-repeat rule catches it, and it must: prost
        // yields a coherent (current.payload, current.root_sig) while a
        // first-wins reader yields an equally coherent, equally root-signed
        // (revoked.payload, revoked.root_sig). The bytes do not name one record.
        let mut ambiguous = len_delim(1, &revoked.payload);
        ambiguous.extend_from_slice(&len_delim(1, &current.payload));
        ambiguous.extend_from_slice(&len_delim(2, &revoked.root_sig));
        ambiguous.extend_from_slice(&len_delim(2, &current.root_sig));

        let mut well_formed = len_delim(1, &survivor.payload);
        well_formed.extend_from_slice(&len_delim(2, &survivor.root_sig));

        // Two contiguous tag-4 occurrences: the ambiguous one, then a good one.
        let mut records_field = len_delim(4, &ambiguous);
        records_field.extend_from_slice(&len_delim(4, &well_formed));

        let set = root
            .sign_grant_set(GRANT_SET_PROFILE_V1, 1, NOW, None, None, vec![revoked])
            .expect("sign set");
        let (start, end) = span_of(&set.payload, 4);
        let mut bytes = set.payload.clone();
        bytes.splice(start..end, records_field);

        assert_eq!(
            GrantSetPayload::decode(bytes.as_slice())
                .expect("prost accepts — the hazard")
                .records[0]
                .payload,
            current.payload,
            "prost takes the last occurrence of each wrapper field"
        );

        let resigned = GrantSet {
            root_sig: sign_raw(&root, GRANT_SET_DOMAIN_LABEL_V1, &bytes),
            payload: bytes,
        };

        // The set INSTALLS. Revocation is by omission, so refusing it outright
        // would strand the seat on its previous set with the grant the operator
        // was revoking still live — fail-open in the one direction that matters.
        // Dropping is fail-closed: a dropped record is more revoked, never less.
        let verified = verify_grant_set(&resigned, &pk, SEAT_A).expect("the set must install");
        assert_eq!(verified.dropped_unverifiable(), 1);
        assert_eq!(verified.records().len(), 1);
        assert_eq!(
            verified.records()[0].grant_id(),
            "grant-survivor",
            "the well-formed record must survive its ambiguous neighbour"
        );
        // Neither reading of the ambiguous wrapper is honoured — not even the
        // one prost produced.
        assert!(
            !verified
                .records()
                .iter()
                .any(|r| r.grant_id() == "grant-revoked" || r.grant_id() == "grant-current")
        );
    }

    #[test]
    fn the_scan_never_refuses_what_the_mint_emits() {
        // Bounds the scan from ABOVE. Any over-strict rule — requiring every
        // known tag present, say — turns this red while every refusal arm above
        // stays green.
        let root = MeshRoot::generate();
        for class in [
            GRANT_CLASS_SSH_ADMISSION,
            GRANT_CLASS_SSH_SIGNING,
            GRANT_CLASS_INFERENCE_EGRESS,
            GRANT_CLASS_PRIVILEGED_COMMAND,
        ] {
            for use_count in [None, Some(1)] {
                for human_in_loop in [false, true] {
                    let mut p = payload(class);
                    p.use_count = use_count;
                    p.human_in_loop = human_in_loop;
                    let record = mint(&root, p).expect("mint");
                    assert_eq!(
                        scan_canonical_grant_wire(&record.payload, GRANT_RECORD_WIRE_FIELDS),
                        Ok(())
                    );
                }
            }
        }

        let record = mint(&root, payload(GRANT_CLASS_SSH_ADMISSION)).expect("mint");
        for scope in [None, Some(SEAT_A)] {
            for refresh in [None, Some(86_400)] {
                for records in [vec![], vec![record.clone()]] {
                    let set = root
                        .sign_grant_set(GRANT_SET_PROFILE_V1, 1, NOW, scope, refresh, records)
                        .expect("sign set");
                    assert_eq!(
                        scan_canonical_grant_wire(&set.payload, GRANT_SET_WIRE_FIELDS),
                        Ok(())
                    );
                }
            }
        }
    }

    #[test]
    fn the_wire_scan_sits_after_the_version_gate_and_the_signature() {
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();
        let original = mint(&root, payload(GRANT_CLASS_SSH_ADMISSION)).expect("mint");

        // Both faults at once. The version gate wins, because the profile
        // SELECTS the label the signature is checked under — moving the scan
        // ahead of profile resolution would change what the frozen refusal
        // vectors report.
        let mut p = payload(GRANT_CLASS_SSH_ADMISSION);
        p.format_version = 2;
        let mut bytes = p.encode_to_vec();
        let (start, _) = span_of(&bytes, 6);
        bytes.splice(start + 1..start + 2, [0x8D, 0x00]);
        assert_eq!(
            verify_mutated_record(&root, bytes).unwrap_err(),
            GrantError::UnsupportedVersion
        );

        // And the signature wins over the scan: an unsigned artifact must not
        // steer which error a seat reports. The signature is WELL-FORMED but
        // does not cover these bytes (it is the original mint's), so the
        // refusal is BadSignature — the arm a scan-first verifier would
        // preempt — rather than BadSignatureEncoding, which a zeroed 64 bytes
        // would report without proving anything about ordering.
        let mut unsigned = original.payload.clone();
        unsigned.splice(0..1, [0x88, 0x00]);
        let record = GrantRecord {
            payload: unsigned,
            root_sig: original.root_sig.clone(),
        };
        assert_eq!(
            verify_grant_record(&record, &pk).unwrap_err(),
            GrantError::BadSignature
        );
    }

    #[test]
    fn the_set_record_ceiling_holds_at_both_edges_at_mint_and_at_verify() {
        // One minting pass covers both edges: the ceiling itself is legal,
        // one past it is not. A test that only exercises N+1 cannot tell a
        // correct bound from an off-by-one that refuses the legal maximum.
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();
        let records: Vec<GrantRecord> = (0..=GRANT_SET_MAX_RECORDS)
            .map(|i| {
                let mut p = payload(GRANT_CLASS_SSH_ADMISSION);
                p.grant_id = format!("grant-{i:05}");
                mint(&root, p).expect("mint")
            })
            .collect();

        let at_ceiling = records[..GRANT_SET_MAX_RECORDS].to_vec();
        let set = root
            .sign_grant_set(GRANT_SET_PROFILE_V1, 1, NOW, None, None, at_ceiling)
            .expect("the ceiling itself is legal at mint");
        assert_eq!(
            verify_grant_set(&set, &pk, SEAT_A)
                .expect("and at verify")
                .records()
                .len(),
            GRANT_SET_MAX_RECORDS
        );
        assert_eq!(
            root.sign_grant_set(GRANT_SET_PROFILE_V1, 1, NOW, None, None, records.clone()),
            Err(GrantError::TooManyRecords)
        );

        // The verify-side mirror, reached the way an external signer that
        // skipped the mint guard would. The ceiling check precedes the
        // duplicate-id check, so cloning one record is enough to overflow it
        // without paying for 1025 more signatures.
        let over = vec![records[0].clone(); GRANT_SET_MAX_RECORDS + 1];
        let raw = GrantSetPayload {
            format_version: GRANT_SET_FORMAT_VERSION_V1,
            seq: 1,
            authority_key_sec1: pk.clone(),
            records: over,
            scope_device_uuid: None,
            issued_at_unix: NOW,
            refresh_interval_secs: None,
        };
        let bytes = raw.encode_to_vec();
        let set = GrantSet {
            root_sig: sign_raw(&root, GRANT_SET_DOMAIN_LABEL_V1, &bytes),
            payload: bytes,
        };
        assert_eq!(
            verify_grant_set(&set, &pk, SEAT_A).unwrap_err(),
            GrantError::TooManyRecords
        );
    }

    #[test]
    fn the_binding_ceiling_holds_at_both_edges_at_mint_and_at_verify() {
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();

        let mut at_ceiling = payload(GRANT_CLASS_SSH_ADMISSION);
        at_ceiling.binding = vec![0xAB; GRANT_MAX_BINDING_BYTES];
        let record = root
            .mint_grant_record(GRANT_SSH_ADMISSION_PROFILE_V1, at_ceiling)
            .expect("the ceiling itself is legal at mint");
        assert_eq!(
            verify_grant_record(&record, &pk)
                .expect("and at verify")
                .valid_at(NOW)
                .expect("inside the window")
                .binding()
                .len(),
            GRANT_MAX_BINDING_BYTES
        );

        let mut over = payload(GRANT_CLASS_SSH_ADMISSION);
        over.binding = vec![0xAB; GRANT_MAX_BINDING_BYTES + 1];
        assert_eq!(mint(&root, over.clone()), Err(GrantError::Malformed));

        // The verify-side mirror on a root-signed payload the mint refused.
        over.format_version = GRANT_FORMAT_VERSION_V1;
        let bytes = over.encode_to_vec();
        let record = GrantRecord {
            root_sig: sign_raw(&root, GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1, &bytes),
            payload: bytes,
        };
        assert_eq!(
            verify_grant_record(&record, &pk).unwrap_err(),
            GrantError::Malformed
        );
    }

    #[test]
    fn the_validity_window_ceiling_holds_at_both_edges_at_mint_and_at_verify() {
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();

        let mut at_max = payload(GRANT_CLASS_SSH_ADMISSION);
        at_max.not_before_unix = NOW;
        at_max.expires_at_unix = NOW + GRANT_MAX_VALIDITY_SECS;
        let record = root
            .mint_grant_record(GRANT_SSH_ADMISSION_PROFILE_V1, at_max)
            .expect("the ceiling itself is legal at mint");
        verify_grant_record(&record, &pk).expect("and at verify");

        // The verify-side mirror one past the ceiling, on a root-signed
        // payload the mint refuses (the mint-side +1 refusal lives in
        // mint_refuses_what_a_well_behaved_signer_never_emits).
        let mut over = payload(GRANT_CLASS_SSH_ADMISSION);
        over.not_before_unix = NOW;
        over.expires_at_unix = NOW + GRANT_MAX_VALIDITY_SECS + 1;
        over.format_version = GRANT_FORMAT_VERSION_V1;
        let bytes = over.encode_to_vec();
        let record = GrantRecord {
            root_sig: sign_raw(&root, GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1, &bytes),
            payload: bytes,
        };
        assert_eq!(
            verify_grant_record(&record, &pk).unwrap_err(),
            GrantError::ValidityWindowExceedsMax
        );
    }

    #[test]
    fn a_compressed_authority_key_is_refused_at_every_door() {
        // A 33-byte compressed SEC1 key names a valid point, but the frozen
        // contract is the full 65-byte uncompressed form only — and no
        // generated mutant can regress equality into ordering here, so the
        // refusal needs its own deterministic pin.
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();
        let mut compressed = Vec::with_capacity(33);
        compressed.push(0x02 | (pk[64] & 1));
        compressed.extend_from_slice(&pk[1..33]);

        let record = mint(&root, payload(GRANT_CLASS_SSH_ADMISSION)).expect("mint");
        assert_eq!(
            verify_grant_record(&record, &compressed).unwrap_err(),
            GrantError::BadAuthorityKey
        );
        let set = root
            .sign_grant_set(GRANT_SET_PROFILE_V1, 1, NOW, None, None, vec![])
            .expect("mint");
        assert_eq!(
            verify_grant_set(&set, &compressed, SEAT_A).unwrap_err(),
            GrantError::BadAuthorityKey
        );
        assert_eq!(
            grant_set_signing_bytes(
                GRANT_SET_PROFILE_V1,
                1,
                NOW,
                None,
                None,
                vec![],
                &compressed
            )
            .unwrap_err(),
            GrantError::BadAuthorityKey
        );
    }

    #[test]
    fn the_external_seam_is_byte_identical_to_the_software_mint() {
        // The cross-language contract the phone's signer depends on: the bytes
        // the device signs are exactly the bytes the software mint signs.
        let root = MeshRoot::generate();
        let record = root
            .mint_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                payload(GRANT_CLASS_SSH_ADMISSION),
            )
            .expect("mint");
        let signing_bytes =
            record_signing_bytes(payload(GRANT_CLASS_SSH_ADMISSION)).expect("signing bytes");
        assert_eq!(
            signing_bytes,
            crate::labeled(GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1, &record.payload)
        );

        let reassembled = assemble_grant_record(
            GRANT_SSH_ADMISSION_PROFILE_V1,
            signing_bytes,
            record.root_sig.clone(),
        )
        .expect("assemble");
        assert_eq!(reassembled, record);
        verify_grant_record(&reassembled, &root.root_public_sec1()).expect("verify");
    }

    #[test]
    fn the_external_set_seam_round_trips() {
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();
        let record = root
            .mint_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                payload(GRANT_CLASS_SSH_ADMISSION),
            )
            .expect("mint");
        let signing_bytes = grant_set_signing_bytes(
            GRANT_SET_PROFILE_V1,
            3,
            NOW,
            None,
            None,
            vec![record.clone()],
            &pk,
        )
        .expect("signing bytes");
        let native = root
            .sign_grant_set(GRANT_SET_PROFILE_V1, 3, NOW, None, None, vec![record])
            .expect("sign set");
        assert_eq!(
            signing_bytes,
            crate::labeled(GRANT_SET_DOMAIN_LABEL_V1, &native.payload)
        );

        let assembled =
            assemble_grant_set(GRANT_SET_PROFILE_V1, signing_bytes, native.root_sig.clone())
                .expect("assemble");
        assert_eq!(assembled, native);
        assert_eq!(
            verify_grant_set(&assembled, &pk, SEAT_A)
                .expect("verify")
                .seq(),
            3
        );
    }

    #[test]
    fn assemble_rejects_a_stale_or_cross_typed_signer_output() {
        let root = MeshRoot::generate();
        let bytes = record_signing_bytes(payload(GRANT_CLASS_SSH_ADMISSION)).expect("bytes");

        assert_eq!(
            root.mint_grant_record(
                GRANT_SSH_SIGNING_PROFILE_V1,
                payload(GRANT_CLASS_SSH_ADMISSION),
            ),
            Err(GrantError::ProfileMismatch),
            "an explicit profile cannot stamp a payload of another class"
        );
        assert_eq!(
            grant_record_signing_bytes(
                GRANT_SSH_SIGNING_PROFILE_V1,
                payload(GRANT_CLASS_SSH_ADMISSION),
            ),
            Err(GrantError::ProfileMismatch)
        );
        let mut wrong_inner = payload(GRANT_CLASS_SSH_SIGNING);
        wrong_inner.format_version = GRANT_FORMAT_VERSION_V1;
        assert_eq!(
            assemble_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                crate::labeled(
                    GRANT_SSH_ADMISSION_PROFILE_V1.domain_label(),
                    &wrong_inner.encode_to_vec(),
                ),
                vec![0; 64],
            ),
            Err(GrantError::ProfileMismatch),
            "a matching label cannot conceal mismatched inner profile fields"
        );
        // The version-only half of the same clause: class matches, only the
        // inner format_version differs.
        let mut wrong_version = payload(GRANT_CLASS_SSH_ADMISSION);
        wrong_version.format_version = 2;
        assert_eq!(
            assemble_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                crate::labeled(
                    GRANT_SSH_ADMISSION_PROFILE_V1.domain_label(),
                    &wrong_version.encode_to_vec(),
                ),
                vec![0; 64],
            ),
            Err(GrantError::ProfileMismatch),
            "a matching class cannot conceal a mismatched inner version"
        );

        // Right bytes, wrong class: caught here rather than surfacing later as
        // an unexplained bad signature.
        assert_eq!(
            assemble_grant_record(GRANT_SSH_SIGNING_PROFILE_V1, bytes.clone(), vec![0; 64]),
            Err(GrantError::SigningBytesLabelMismatch)
        );
        assert_eq!(
            assemble_grant_record(profile_for_class(404), bytes.clone(), vec![0; 64]),
            Err(GrantError::UnknownClass)
        );
        assert_eq!(
            assemble_grant_set(GRANT_SET_PROFILE_V1, bytes, vec![0; 64]),
            Err(GrantError::SigningBytesLabelMismatch)
        );

        let v2_payload = GrantSetPayload {
            format_version: 2,
            seq: 1,
            authority_key_sec1: root.root_public_sec1(),
            records: vec![],
            scope_device_uuid: None,
            issued_at_unix: NOW,
            refresh_interval_secs: None,
        };
        assert_eq!(
            assemble_grant_set(
                GRANT_SET_PROFILE_V1,
                crate::labeled(
                    GRANT_SET_PROFILE_V1.domain_label(),
                    &v2_payload.encode_to_vec(),
                ),
                vec![0; 64],
            ),
            Err(GrantError::ProfileMismatch)
        );

        let set_bytes = grant_set_signing_bytes(
            GRANT_SET_PROFILE_V1,
            1,
            NOW,
            None,
            None,
            vec![],
            &root.root_public_sec1(),
        )
        .expect("bytes");
        assert_eq!(
            assemble_grant_record(GRANT_SSH_ADMISSION_PROFILE_V1, set_bytes, vec![0; 64]),
            Err(GrantError::SigningBytesLabelMismatch)
        );
    }

    #[test]
    fn the_external_set_seam_requires_a_full_sec1_authority_key() {
        assert_eq!(
            grant_set_signing_bytes(GRANT_SET_PROFILE_V1, 1, NOW, None, None, vec![], b"short"),
            Err(GrantError::BadAuthorityKey)
        );
    }

    #[test]
    fn every_registered_profile_has_a_distinct_non_prefixing_label() {
        // The same guard the crate-wide freeze table applies, kept local so a
        // new or retired profile cannot escape collision review.
        let labels: Vec<&[u8]> = ALL_GRANT_PROFILES
            .iter()
            .map(|profile| profile.domain_label())
            .chain(
                ALL_GRANT_SET_PROFILES
                    .iter()
                    .map(|profile| profile.domain_label()),
            )
            .collect();
        for (i, a) in labels.iter().enumerate() {
            assert_eq!(a.last(), Some(&0u8), "labels are NUL-terminated");
            for (j, b) in labels.iter().enumerate() {
                if i != j {
                    assert!(!a.starts_with(b), "labels must not prefix one another");
                }
            }
        }
        assert_eq!(
            resolve_grant_profile(0, GRANT_FORMAT_VERSION_V1),
            Err(GrantError::UnknownClass)
        );
        assert_eq!(
            resolve_grant_profile(u32::MAX, GRANT_FORMAT_VERSION_V1),
            Err(GrantError::UnknownClass)
        );
    }

    #[test]
    fn the_clock_gate_brackets_the_window_exactly() {
        // Lower bound inclusive, upper bound exclusive — the grain the whole
        // crate uses. The binding is unreachable outside it.
        let root = MeshRoot::generate();
        let record = root
            .mint_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                payload(GRANT_CLASS_SSH_ADMISSION),
            )
            .expect("mint");
        let verified = verify_grant_record(&record, &root.root_public_sec1()).expect("verify");
        assert!(verified.valid_at(NOW - 1).is_none(), "before not_before");
        assert!(verified.valid_at(NOW).is_some(), "not_before is inclusive");
        assert!(verified.valid_at(NOW + 3599).is_some(), "inside");
        assert!(
            verified.valid_at(NOW + 3600).is_none(),
            "expires_at is exclusive"
        );
        assert!(verified.valid_at(u64::MAX).is_none(), "long expired");
    }

    #[test]
    fn a_fleet_wide_set_is_accepted_by_any_seat() {
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();
        let set = root
            .sign_grant_set(GRANT_SET_PROFILE_V1, 1, NOW, None, None, vec![])
            .expect("sign set");
        for seat in [SEAT_A, SEAT_B, SEAT_Z] {
            let verified = verify_grant_set(&set, &pk, seat).expect("fleet-wide set verifies");
            assert_eq!(verified.scope_device_uuid(), None);
        }
    }

    #[test]
    fn a_scoped_set_is_refused_by_every_other_seat() {
        // Without this gate, per-seat distribution is unsound: a grant set is
        // root-signed but not secret, so handing seat B the set composed for
        // seat C would install cleanly and read as "all of B's grants were
        // omitted" — stripping B of authorization with a public artifact.
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();
        let record = root
            .mint_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                payload(GRANT_CLASS_SSH_ADMISSION),
            )
            .expect("mint");
        let set = root
            .sign_grant_set(
                GRANT_SET_PROFILE_V1,
                1,
                NOW,
                Some(SEAT_A),
                None,
                vec![record],
            )
            .expect("sign set");

        let mine = verify_grant_set(&set, &pk, SEAT_A).expect("the named seat accepts");
        assert_eq!(mine.scope_device_uuid(), Some(SEAT_A));
        assert_eq!(mine.records().len(), 1);

        assert_eq!(
            verify_grant_set(&set, &pk, SEAT_B).unwrap_err(),
            GrantError::ScopeMismatch
        );
    }

    #[test]
    fn verify_drops_every_copy_of_a_duplicated_id_but_still_installs() {
        // Mint refuses duplicates outright, so this state means a signer bug.
        // Verify must not refuse the set: a seat that cannot install a set can
        // no longer receive revocations, so one composer bug would freeze the
        // fleet's authorization state.
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();
        let dup_a = root
            .mint_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                payload(GRANT_CLASS_SSH_ADMISSION),
            )
            .expect("mint");
        let dup_b = root
            .mint_grant_record(
                GRANT_INFERENCE_EGRESS_PROFILE_V1,
                payload(GRANT_CLASS_INFERENCE_EGRESS),
            )
            .expect("mint");
        let mut unique_payload = payload(GRANT_CLASS_SSH_SIGNING);
        unique_payload.grant_id = "grant-unique".into();
        let unique = mint(&root, unique_payload).expect("mint");

        // Assemble past the mint guard, the way a buggy external signer would.
        let signing_bytes = grant_set_signing_bytes(
            GRANT_SET_PROFILE_V1,
            9,
            NOW,
            None,
            None,
            vec![dup_a, dup_b, unique],
            &pk,
        );
        assert_eq!(
            signing_bytes.as_ref().unwrap_err(),
            &GrantError::DuplicateGrantId,
            "the mint-side guard still refuses at the source"
        );

        let payload_bytes = GrantSetPayload {
            format_version: GRANT_SET_FORMAT_VERSION_V1,
            seq: 9,
            authority_key_sec1: pk.clone(),
            records: vec![
                mint(&root, payload(GRANT_CLASS_SSH_ADMISSION)).expect("mint"),
                mint(&root, payload(GRANT_CLASS_INFERENCE_EGRESS)).expect("mint"),
                {
                    let mut p = payload(GRANT_CLASS_SSH_SIGNING);
                    p.grant_id = "grant-unique".into();
                    mint(&root, p).expect("mint")
                },
            ],
            scope_device_uuid: None,
            issued_at_unix: NOW,
            refresh_interval_secs: None,
        }
        .encode_to_vec();
        let set = GrantSet {
            root_sig: sign_raw(&root, GRANT_SET_DOMAIN_LABEL_V1, &payload_bytes),
            payload: payload_bytes,
        };

        let verified = verify_grant_set(&set, &pk, SEAT_A).expect("the set still installs");
        assert_eq!(verified.seq(), 9);
        assert_eq!(verified.records().len(), 1, "both duplicates dropped");
        assert_eq!(verified.records()[0].grant_id(), "grant-unique");
        assert_eq!(verified.dropped_duplicate_ids(), ["grant-0001"]);
        assert_eq!(verified.dropped_unverifiable(), 0);

        // Multiplicity: two distinct duplicated ids, one a triplicate —
        // every copy of both drops, and the (BTreeSet-sorted) dup list
        // carries each id once.
        let mut second = payload(GRANT_CLASS_SSH_SIGNING);
        second.grant_id = "grant-0002".into();
        let payload_bytes = GrantSetPayload {
            format_version: GRANT_SET_FORMAT_VERSION_V1,
            seq: 10,
            authority_key_sec1: pk.clone(),
            records: vec![
                mint(&root, payload(GRANT_CLASS_SSH_ADMISSION)).expect("mint"),
                mint(&root, second.clone()).expect("mint"),
                mint(&root, payload(GRANT_CLASS_INFERENCE_EGRESS)).expect("mint"),
                mint(&root, second).expect("mint"),
                mint(&root, payload(GRANT_CLASS_PRIVILEGED_COMMAND)).expect("mint"),
                {
                    let mut p = payload(GRANT_CLASS_SSH_SIGNING);
                    p.grant_id = "grant-unique".into();
                    mint(&root, p).expect("mint")
                },
            ],
            scope_device_uuid: None,
            issued_at_unix: NOW,
            refresh_interval_secs: None,
        }
        .encode_to_vec();
        let set = GrantSet {
            root_sig: sign_raw(&root, GRANT_SET_DOMAIN_LABEL_V1, &payload_bytes),
            payload: payload_bytes,
        };
        let verified = verify_grant_set(&set, &pk, SEAT_A).expect("still installs");
        assert_eq!(verified.records().len(), 1);
        assert_eq!(verified.records()[0].grant_id(), "grant-unique");
        assert_eq!(
            verified.dropped_duplicate_ids(),
            ["grant-0001", "grant-0002"]
        );
        assert_eq!(verified.dropped_unverifiable(), 0);
    }

    #[test]
    fn the_set_reports_how_many_records_it_dropped() {
        let root = MeshRoot::generate();
        let other = MeshRoot::generate();
        let good = root
            .mint_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                payload(GRANT_CLASS_SSH_ADMISSION),
            )
            .expect("mint");
        let mut foreign_payload = payload(GRANT_CLASS_SSH_ADMISSION);
        foreign_payload.grant_id = "grant-foreign".into();
        let foreign = mint(&other, foreign_payload).expect("mint");
        let set = root
            .sign_grant_set(
                GRANT_SET_PROFILE_V1,
                1,
                NOW,
                None,
                None,
                vec![good, foreign],
            )
            .expect("sign set");
        let verified =
            verify_grant_set(&set, &root.root_public_sec1(), SEAT_A).expect("verify set");
        assert_eq!(verified.records().len(), 1);
        assert_eq!(verified.dropped_unverifiable(), 1);
        assert!(verified.dropped_duplicate_ids().is_empty());
    }

    #[test]
    fn a_set_sequence_outside_the_wire_range_is_refused_at_mint_and_at_verify() {
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();

        assert_eq!(
            root.sign_grant_set(GRANT_SET_PROFILE_V1, 0, NOW, None, None, vec![]),
            Err(GrantError::Malformed)
        );
        assert_eq!(
            grant_set_signing_bytes(GRANT_SET_PROFILE_V1, 0, NOW, None, None, vec![], &pk),
            Err(GrantError::Malformed)
        );
        assert_eq!(
            root.sign_grant_set(
                GRANT_SET_PROFILE_V1,
                GRANT_SET_MAX_SEQ + 1,
                NOW,
                None,
                None,
                vec![]
            ),
            Err(GrantError::SeqExceedsMax)
        );
        assert_eq!(
            grant_set_signing_bytes(GRANT_SET_PROFILE_V1, u64::MAX, NOW, None, None, vec![], &pk),
            Err(GrantError::SeqExceedsMax)
        );
        root.sign_grant_set(GRANT_SET_PROFILE_V1, 1, NOW, None, None, vec![])
            .expect("the initial sequence is legal");

        // The ceiling itself is admissible, and therefore terminal under
        // install-iff-greater. This boundary test is deliberately honest about
        // the finite range: signer-owned +1 sequencing, not the ceiling, makes
        // the value unreachable over the product's lifetime.
        let at_ceiling = root
            .sign_grant_set(
                GRANT_SET_PROFILE_V1,
                GRANT_SET_MAX_SEQ,
                NOW,
                None,
                None,
                vec![],
            )
            .expect("the ceiling value is legal");
        verify_grant_set(&at_ceiling, &pk, SEAT_A)
            .expect("and legal at verify — the verify-side ceiling is inclusive too");

        // Assemble past the mint guard, the way an external signer that
        // skipped it would. Both ends are independently re-enforced at verify.
        for (seq, expected) in [
            (0, GrantError::Malformed),
            (u64::MAX, GrantError::SeqExceedsMax),
        ] {
            let payload_bytes = GrantSetPayload {
                format_version: GRANT_SET_FORMAT_VERSION_V1,
                seq,
                authority_key_sec1: pk.clone(),
                records: vec![],
                scope_device_uuid: None,
                issued_at_unix: NOW,
                refresh_interval_secs: None,
            }
            .encode_to_vec();
            let poisoned = GrantSet {
                root_sig: sign_raw(&root, GRANT_SET_DOMAIN_LABEL_V1, &payload_bytes),
                payload: payload_bytes,
            };
            assert_eq!(
                verify_grant_set(&poisoned, &pk, SEAT_A).unwrap_err(),
                expected
            );
        }
    }

    #[test]
    fn a_declared_refresh_interval_survives_the_round_trip() {
        // Carried, not enforced: this crate transports the signer's declared
        // cadence; min(signer_declared, locally_configured) is the enforcement
        // layer's question, asked through the accessor this pins.
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();
        let set = root
            .sign_grant_set(GRANT_SET_PROFILE_V1, 4, NOW, None, Some(86_400), vec![])
            .expect("sign set");
        let verified = verify_grant_set(&set, &pk, SEAT_A).expect("verify");
        assert_eq!(verified.refresh_interval_secs(), Some(86_400));

        // The external seam carries it byte-identically — the phone's
        // cross-language contract, field included.
        let signing_bytes = grant_set_signing_bytes(
            GRANT_SET_PROFILE_V1,
            4,
            NOW,
            None,
            Some(86_400),
            vec![],
            &pk,
        )
        .expect("bytes");
        assert_eq!(
            signing_bytes,
            crate::labeled(GRANT_SET_DOMAIN_LABEL_V1, &set.payload)
        );
    }

    #[test]
    fn an_undeclared_refresh_interval_is_absent_not_zero() {
        // prost `optional`: None emits no tag-7 bytes at all, so absent and
        // Some(0) are distinguishable on the wire — and only absent is legal.
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();
        let set = root
            .sign_grant_set(GRANT_SET_PROFILE_V1, 5, NOW, None, None, vec![])
            .expect("sign set");
        let decoded = GrantSetPayload::decode(set.payload.as_slice()).expect("decode");
        assert_eq!(decoded.refresh_interval_secs, None);
        assert_eq!(
            verify_grant_set(&set, &pk, SEAT_A)
                .expect("verify")
                .refresh_interval_secs(),
            None
        );
    }

    #[test]
    fn a_zero_refresh_interval_is_refused_at_mint() {
        // Present ⇒ nonzero: a zero cadence declares every set stale at birth
        // (the use_count precedent) — refused at the source rather than
        // shipped as a puzzle.
        let root = MeshRoot::generate();
        assert_eq!(
            root.sign_grant_set(GRANT_SET_PROFILE_V1, 1, NOW, None, Some(0), vec![]),
            Err(GrantError::ZeroRefreshInterval)
        );
    }

    #[test]
    fn a_zero_refresh_interval_is_refused_at_the_external_seam() {
        let root = MeshRoot::generate();
        assert_eq!(
            grant_set_signing_bytes(
                GRANT_SET_PROFILE_V1,
                1,
                NOW,
                None,
                Some(0),
                vec![],
                &root.root_public_sec1()
            ),
            Err(GrantError::ZeroRefreshInterval)
        );
    }

    #[test]
    fn a_zero_refresh_interval_is_refused_at_verify() {
        // Assemble past the mint guard, the way an external signer that
        // skipped it would — this exercises the inline mirror, not
        // check_set_shape.
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();
        let payload_bytes = GrantSetPayload {
            format_version: GRANT_SET_FORMAT_VERSION_V1,
            seq: 1,
            authority_key_sec1: pk.clone(),
            records: vec![],
            scope_device_uuid: None,
            issued_at_unix: NOW,
            refresh_interval_secs: Some(0),
        }
        .encode_to_vec();
        let poisoned = GrantSet {
            root_sig: sign_raw(&root, GRANT_SET_DOMAIN_LABEL_V1, &payload_bytes),
            payload: payload_bytes,
        };
        assert_eq!(
            verify_grant_set(&poisoned, &pk, SEAT_A).unwrap_err(),
            GrantError::ZeroRefreshInterval
        );
    }

    #[test]
    fn the_human_in_loop_mark_survives_the_round_trip() {
        // The mark must be readable both before and behind the clock gate: the
        // verdict layer reads it through CurrentGrantRecord, and a read surface
        // must be able to explain an expired marked grant too.
        let root = MeshRoot::generate();
        let pk = root.root_public_sec1();

        let unmarked = root
            .mint_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                payload(GRANT_CLASS_SSH_ADMISSION),
            )
            .expect("mint");
        let verified = verify_grant_record(&unmarked, &pk).expect("verify");
        assert!(!verified.human_in_loop(), "absent on the wire ⇒ false");
        assert!(!verified.valid_at(NOW).expect("live").human_in_loop());

        let mut marked_payload = payload(GRANT_CLASS_SSH_SIGNING);
        marked_payload.human_in_loop = true;
        let marked = mint(&root, marked_payload).expect("mint");
        let verified = verify_grant_record(&marked, &pk).expect("verify");
        assert!(verified.human_in_loop());
        assert!(verified.valid_at(NOW).expect("live").human_in_loop());
    }

    #[test]
    fn the_human_in_loop_mark_is_covered_by_the_signature() {
        // The mark only weakens a grant, so an attacker's edit is always a
        // clear-the-bit. That edit must invalidate the signature — otherwise a
        // courier could strip every human-in-loop mark in the fleet and turn
        // prompt-gated grants into auto-allows.
        let root = MeshRoot::generate();
        let mut marked_payload = payload(GRANT_CLASS_SSH_SIGNING);
        marked_payload.human_in_loop = true;
        let record = mint(&root, marked_payload).expect("mint");

        let mut decoded = GrantRecordPayload::decode(record.payload.as_slice()).expect("decode");
        decoded.human_in_loop = false;
        let stripped = GrantRecord {
            payload: decoded.encode_to_vec(),
            root_sig: record.root_sig,
        };
        assert_eq!(
            verify_grant_record(&stripped, &root.root_public_sec1()).unwrap_err(),
            GrantError::BadSignature
        );
    }

    #[test]
    fn the_profile_registry_is_keyed_on_class_and_version() {
        assert_eq!(
            resolve_grant_profile(GRANT_CLASS_SSH_ADMISSION, GRANT_FORMAT_VERSION_V1),
            Ok(GRANT_SSH_ADMISSION_PROFILE_V1)
        );
        assert_eq!(
            resolve_grant_profile(GRANT_CLASS_SSH_ADMISSION, GRANT_FORMAT_VERSION_V1 + 1),
            Err(GrantError::UnsupportedVersion)
        );
        assert_eq!(
            resolve_grant_profile(GRANT_CLASS_SSH_ADMISSION, 0),
            Err(GrantError::UnsupportedVersion)
        );
    }

    #[test]
    fn two_mint_current_profiles_for_one_class_refuse_rather_than_pick_by_position() {
        // The production table cannot reach this state — a duplicate class is a
        // COMPILE error (the const block beside MINT_CURRENT_GRANT_PROFILES).
        // This covers the other half: any table, including the synthetic ones
        // these tests build, must refuse the ambiguity rather than resolve it by
        // list position, which would silently choose which version new records
        // are signed under.
        const V2: GrantProfile = GrantProfile {
            class: GRANT_CLASS_SSH_ADMISSION,
            format_version: 2,
            domain_label: b"nonnormative-test-ssh-admission-v2\0",
            signature_suite: GrantSignatureSuite::P256EcdsaSha256Fixed64,
        };
        const AMBIGUOUS: &[GrantProfile] = &[GRANT_SSH_ADMISSION_PROFILE_V1, V2];

        assert_eq!(
            resolve_mint_current_grant_profile_in(AMBIGUOUS, GRANT_CLASS_SSH_ADMISSION),
            Err(GrantError::ProfileMismatch)
        );
        // Order-independent: reversing the table must not change the verdict,
        // which is exactly what `find()` could not promise.
        const REVERSED: &[GrantProfile] = &[V2, GRANT_SSH_ADMISSION_PROFILE_V1];
        assert_eq!(
            resolve_mint_current_grant_profile_in(REVERSED, GRANT_CLASS_SSH_ADMISSION),
            Err(GrantError::ProfileMismatch)
        );
        // An unrelated class in the same table still resolves.
        assert_eq!(
            resolve_mint_current_grant_profile_in(
                &[
                    GRANT_SSH_ADMISSION_PROFILE_V1,
                    V2,
                    GRANT_SSH_SIGNING_PROFILE_V1
                ],
                GRANT_CLASS_SSH_SIGNING,
            ),
            Ok(GRANT_SSH_SIGNING_PROFILE_V1)
        );
    }

    #[test]
    fn production_profile_registries_are_coherent() {
        let mut registered_keys = BTreeSet::new();
        for profile in ALL_GRANT_PROFILES {
            assert!(is_known_grant_class(profile.class()));
            assert!(!matches!(profile.class(), 0 | u32::MAX));
            assert!(!matches!(profile.format_version(), 0 | u32::MAX));
            assert!(
                registered_keys.insert((profile.class(), profile.format_version())),
                "registered record-profile identities must be unique"
            );
            assert_eq!(
                profile.signature_suite(),
                GrantSignatureSuite::P256EcdsaSha256Fixed64
            );
        }

        let mut accepted_keys = BTreeSet::new();
        for profile in SUPPORTED_GRANT_PROFILES {
            assert!(
                ALL_GRANT_PROFILES.contains(profile),
                "reader-supported profiles must have an immutable registered identity"
            );
            assert!(
                accepted_keys.insert((profile.class(), profile.format_version())),
                "duplicate accepted record-profile key"
            );
            assert_eq!(
                resolve_grant_profile(profile.class(), profile.format_version()),
                Ok(*profile),
                "every accepted entry must resolve to itself"
            );
        }

        let known_classes = [
            GRANT_CLASS_SSH_ADMISSION,
            GRANT_CLASS_SSH_SIGNING,
            GRANT_CLASS_INFERENCE_EGRESS,
            GRANT_CLASS_PRIVILEGED_COMMAND,
        ];
        assert_eq!(MINT_CURRENT_GRANT_PROFILES.len(), known_classes.len());
        let mut current_classes = BTreeSet::new();
        for profile in MINT_CURRENT_GRANT_PROFILES {
            assert!(
                current_classes.insert(profile.class()),
                "each class has exactly one mint-current profile"
            );
            assert!(
                SUPPORTED_GRANT_PROFILES.contains(profile),
                "mint-current must be reader-supported"
            );
            assert_eq!(
                resolve_mint_current_grant_profile(profile.class()),
                Ok(*profile)
            );
        }
        assert_eq!(
            current_classes,
            known_classes.into_iter().collect(),
            "every known class has one mint-current profile"
        );

        let mut registered_set_versions = BTreeSet::new();
        for profile in ALL_GRANT_SET_PROFILES {
            assert!(!matches!(profile.format_version(), 0 | u32::MAX));
            assert!(
                registered_set_versions.insert(profile.format_version()),
                "registered set-profile identities must be unique"
            );
            assert_eq!(
                profile.signature_suite(),
                GrantSignatureSuite::P256EcdsaSha256Fixed64
            );
        }

        let mut set_versions = BTreeSet::new();
        for profile in SUPPORTED_GRANT_SET_PROFILES {
            assert!(
                ALL_GRANT_SET_PROFILES.contains(profile),
                "reader-supported set profiles must have an immutable registered identity"
            );
            assert!(
                set_versions.insert(profile.format_version()),
                "duplicate accepted set-profile version"
            );
            assert_eq!(
                resolve_grant_set_profile(profile.format_version()),
                Ok(*profile),
                "every accepted set entry must resolve to itself"
            );
        }
        assert!(
            SUPPORTED_GRANT_SET_PROFILES.contains(&MINT_CURRENT_GRANT_SET_PROFILE),
            "mint-current set profile must be reader-supported"
        );
        assert_eq!(
            mint_current_grant_set_profile(),
            MINT_CURRENT_GRANT_SET_PROFILE
        );
    }

    #[test]
    fn a_per_class_v2_transition_does_not_enable_v2_for_other_classes() {
        const SSH_SIGNING_V2_LABEL: &[u8] = b"proxenos-grant-ssh-signing-v2\0";
        const SSH_SIGNING_V2: GrantProfile = GrantProfile {
            class: GRANT_CLASS_SSH_SIGNING,
            format_version: 2,
            domain_label: SSH_SIGNING_V2_LABEL,
            signature_suite: GrantSignatureSuite::P256EcdsaSha256Fixed64,
        };
        const TRANSITION: &[GrantProfile] = &[
            GRANT_SSH_ADMISSION_PROFILE_V1,
            GRANT_SSH_SIGNING_PROFILE_V1,
            GRANT_INFERENCE_EGRESS_PROFILE_V1,
            GRANT_PRIVILEGED_COMMAND_PROFILE_V1,
            SSH_SIGNING_V2,
        ];
        const RETIRED: &[GrantProfile] = &[
            GRANT_SSH_ADMISSION_PROFILE_V1,
            GRANT_INFERENCE_EGRESS_PROFILE_V1,
            GRANT_PRIVILEGED_COMMAND_PROFILE_V1,
            SSH_SIGNING_V2,
        ];
        const NO_SSH_SIGNING: &[GrantProfile] = &[
            GRANT_SSH_ADMISSION_PROFILE_V1,
            GRANT_INFERENCE_EGRESS_PROFILE_V1,
        ];

        assert_eq!(
            resolve_grant_profile_in(TRANSITION, GRANT_CLASS_SSH_SIGNING, 2),
            Ok(SSH_SIGNING_V2)
        );
        assert_eq!(
            resolve_grant_profile_in(TRANSITION, GRANT_CLASS_SSH_ADMISSION, 2),
            Err(GrantError::UnsupportedProfile)
        );
        assert_eq!(
            resolve_grant_profile_in(TRANSITION, 404, 2),
            Err(GrantError::UnknownClass)
        );
        assert_eq!(
            resolve_grant_profile_in(TRANSITION, GRANT_CLASS_SSH_SIGNING, 3),
            Err(GrantError::UnsupportedVersion)
        );
        assert_eq!(
            resolve_grant_profile_in(RETIRED, GRANT_CLASS_SSH_SIGNING, 1),
            Err(GrantError::UnsupportedProfile),
            "retiring one pair must not retire v1 for other classes"
        );
        assert_eq!(
            resolve_grant_profile_in(RETIRED, GRANT_CLASS_SSH_ADMISSION, 1),
            Ok(GRANT_SSH_ADMISSION_PROFILE_V1)
        );
        assert_eq!(
            resolve_grant_profile_in(NO_SSH_SIGNING, GRANT_CLASS_SSH_SIGNING, 1),
            Err(GrantError::UnsupportedProfile),
            "class knowledge is independent of which pairs remain accepted"
        );

        let root = MeshRoot::generate();
        for (class, version, expected) in [
            (GRANT_CLASS_SSH_ADMISSION, 2, GrantError::UnsupportedProfile),
            (404, 2, GrantError::UnknownClass),
            (GRANT_CLASS_SSH_SIGNING, 3, GrantError::UnsupportedVersion),
        ] {
            let mut payload = payload(class);
            payload.format_version = version;
            let record = GrantRecord {
                payload: payload.encode_to_vec(),
                root_sig: vec![],
            };
            assert_eq!(
                verify_grant_record_with_profiles(&record, &root.root_public_sec1(), TRANSITION,)
                    .unwrap_err(),
                expected,
                "profile resolution must precede signature parsing"
            );
        }
    }

    #[test]
    fn accepted_record_profiles_can_outlive_their_mint_window() {
        const V2_LABEL: &[u8] = b"proxenos-grant-ssh-signing-v2\0";
        const V2: GrantProfile = GrantProfile {
            class: GRANT_CLASS_SSH_SIGNING,
            format_version: 2,
            domain_label: V2_LABEL,
            signature_suite: GrantSignatureSuite::P256EcdsaSha256Fixed64,
        };
        const ACCEPTED: &[GrantProfile] = &[GRANT_SSH_SIGNING_PROFILE_V1, V2];
        const CURRENT: &[GrantProfile] = &[V2];

        let root = MeshRoot::generate();
        let v1_payload = payload(GRANT_CLASS_SSH_SIGNING);
        let v1 = root
            .mint_grant_record(GRANT_SSH_SIGNING_PROFILE_V1, v1_payload.clone())
            .expect("production launch profile mints");
        assert_eq!(
            verify_grant_record_with_profiles(&v1, &root.root_public_sec1(), ACCEPTED)
                .expect("legacy record stays accepted")
                .profile(),
            GRANT_SSH_SIGNING_PROFILE_V1
        );
        let v1_signing_bytes = grant_signing_message(
            GRANT_SSH_SIGNING_PROFILE_V1.signature_suite(),
            GRANT_SSH_SIGNING_PROFILE_V1.domain_label(),
            &v1.payload,
        );
        assert_eq!(
            assemble_grant_record_with_profiles(
                GRANT_SSH_SIGNING_PROFILE_V1,
                v1_signing_bytes,
                v1.root_sig,
                ACCEPTED,
            )
            .expect("assembly accepts every reader-supported profile")
            .payload,
            v1.payload
        );

        assert_eq!(
            mint_grant_record_with_profiles(
                &root,
                GRANT_SSH_SIGNING_PROFILE_V1,
                v1_payload.clone(),
                ACCEPTED,
                CURRENT,
            ),
            Err(GrantError::ProfileNotMintCurrent)
        );
        assert_eq!(
            grant_record_signing_bytes_with_profiles(
                GRANT_SSH_SIGNING_PROFILE_V1,
                v1_payload,
                ACCEPTED,
                CURRENT,
            ),
            Err(GrantError::ProfileNotMintCurrent)
        );

        let v2 = mint_grant_record_with_profiles(
            &root,
            V2,
            payload(GRANT_CLASS_SSH_SIGNING),
            ACCEPTED,
            CURRENT,
        )
        .expect("the new current profile mints");
        assert_eq!(
            verify_grant_record_with_profiles(&v2, &root.root_public_sec1(), ACCEPTED)
                .expect("new profile verifies")
                .profile(),
            V2
        );
    }

    #[test]
    fn zero_and_max_are_permanently_reserved_profile_identifiers() {
        const FORBIDDEN_RECORD: GrantProfile = GrantProfile {
            class: GRANT_CLASS_SSH_ADMISSION,
            format_version: u32::MAX,
            domain_label: b"forbidden\0",
            signature_suite: GrantSignatureSuite::P256EcdsaSha256Fixed64,
        };
        const FORBIDDEN_SET: GrantSetProfile = GrantSetProfile {
            format_version: u32::MAX,
            domain_label: b"forbidden-set\0",
            signature_suite: GrantSignatureSuite::P256EcdsaSha256Fixed64,
        };
        for version in [0, u32::MAX] {
            assert_eq!(
                resolve_grant_profile(GRANT_CLASS_SSH_ADMISSION, version),
                Err(GrantError::UnsupportedVersion)
            );
            assert_eq!(
                resolve_grant_set_profile(version),
                Err(GrantError::UnsupportedVersion)
            );
        }
        assert_eq!(
            resolve_grant_profile_in(
                &[GRANT_SSH_ADMISSION_PROFILE_V1, FORBIDDEN_RECORD],
                GRANT_CLASS_SSH_ADMISSION,
                u32::MAX,
            ),
            Err(GrantError::UnsupportedVersion),
            "even an erroneous table entry cannot unreserve max"
        );
        assert_eq!(
            resolve_grant_set_profile_in(&[GRANT_SET_PROFILE_V1, FORBIDDEN_SET], u32::MAX),
            Err(GrantError::UnsupportedVersion)
        );
        for class in [0, u32::MAX] {
            assert_eq!(
                resolve_grant_profile(class, GRANT_FORMAT_VERSION_V1),
                Err(GrantError::UnknownClass)
            );
        }
    }

    #[test]
    fn synthetic_v2_verification_carries_the_resolved_profile() {
        const V2_LABEL: &[u8] = b"proxenos-grant-ssh-signing-v2\0";
        const V2: GrantProfile = GrantProfile {
            class: GRANT_CLASS_SSH_SIGNING,
            format_version: 2,
            domain_label: V2_LABEL,
            signature_suite: GrantSignatureSuite::P256EcdsaSha256Fixed64,
        };
        const TRANSITION: &[GrantProfile] = &[GRANT_SSH_SIGNING_PROFILE_V1, V2];

        let root = MeshRoot::generate();
        let mut payload = payload(GRANT_CLASS_SSH_SIGNING);
        payload.format_version = 2;
        let bytes = payload.encode_to_vec();
        let record = GrantRecord {
            root_sig: sign_raw(&root, V2_LABEL, &bytes),
            payload: bytes,
        };

        assert_eq!(
            verify_grant_record(&record, &root.root_public_sec1()).unwrap_err(),
            GrantError::UnsupportedVersion,
            "production remains v1-only"
        );
        let verified =
            verify_grant_record_with_profiles(&record, &root.root_public_sec1(), TRANSITION)
                .expect("transition registry accepts the one v2 pair");
        assert_eq!(verified.profile(), V2);
        assert_eq!(verified.valid_at(NOW).unwrap().profile(), V2);
    }

    #[test]
    fn mixed_set_behavior_changes_only_with_the_record_profile_registry() {
        const V2_LABEL: &[u8] = b"proxenos-grant-ssh-signing-v2\0";
        const V2: GrantProfile = GrantProfile {
            class: GRANT_CLASS_SSH_SIGNING,
            format_version: 2,
            domain_label: V2_LABEL,
            signature_suite: GrantSignatureSuite::P256EcdsaSha256Fixed64,
        };
        const TRANSITION: &[GrantProfile] = &[
            GRANT_SSH_ADMISSION_PROFILE_V1,
            GRANT_SSH_SIGNING_PROFILE_V1,
            V2,
        ];

        let root = MeshRoot::generate();
        let v1 = root
            .mint_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                payload(GRANT_CLASS_SSH_ADMISSION),
            )
            .expect("mint v1");
        let mut v2_payload = payload(GRANT_CLASS_SSH_SIGNING);
        v2_payload.format_version = 2;
        v2_payload.grant_id = "grant-v2".into();
        let v2_bytes = v2_payload.encode_to_vec();
        let v2 = GrantRecord {
            root_sig: sign_raw(&root, V2_LABEL, &v2_bytes),
            payload: v2_bytes,
        };
        let set = root
            .sign_grant_set(GRANT_SET_PROFILE_V1, 1, NOW, None, None, vec![v1, v2])
            .expect("sign mixed set");

        let production = verify_grant_set(&set, &root.root_public_sec1(), SEAT_A)
            .expect("unsupported nested records drop, not poison the set");
        assert_eq!(production.records().len(), 1);
        assert_eq!(production.dropped_unverifiable(), 1);
        assert_eq!(production.profile(), GRANT_SET_PROFILE_V1);

        let transition = verify_grant_set_with_profiles(
            &set,
            &root.root_public_sec1(),
            SEAT_A,
            SUPPORTED_GRANT_SET_PROFILES,
            TRANSITION,
        )
        .expect("the same v1 set accepts its newly supported nested pair");
        assert_eq!(transition.records().len(), 2);
        assert_eq!(transition.dropped_unverifiable(), 0);
        assert_eq!(transition.records()[1].profile(), V2);
    }

    #[test]
    fn set_profiles_evolve_independently_of_record_profiles() {
        // This synthetic v2 rehearses REGISTRY and SIGNATURE-LABEL evolution
        // only: its payload deliberately retains the v1 wire layout, so
        // decoding it through the v1 wire view is sound here. A REAL second
        // set profile must bring wire-view dispatch first —
        // `a_second_set_profile_requires_wire_view_dispatch` is the tripwire.
        const SET_V2_LABEL: &[u8] = b"proxenos-grant-set-v2\0";
        const SET_V2: GrantSetProfile = GrantSetProfile {
            format_version: 2,
            domain_label: SET_V2_LABEL,
            signature_suite: GrantSignatureSuite::P256EcdsaSha256Fixed64,
        };
        const SET_TRANSITION: &[GrantSetProfile] = &[GRANT_SET_PROFILE_V1, SET_V2];

        let root = MeshRoot::generate();
        let record = root
            .mint_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                payload(GRANT_CLASS_SSH_ADMISSION),
            )
            .expect("mint v1 record");
        let payload = GrantSetPayload {
            format_version: 2,
            seq: 1,
            authority_key_sec1: root.root_public_sec1(),
            records: vec![record],
            scope_device_uuid: None,
            issued_at_unix: NOW,
            refresh_interval_secs: None,
        };
        let bytes = payload.encode_to_vec();
        let set = GrantSet {
            root_sig: sign_raw(&root, SET_V2_LABEL, &bytes),
            payload: bytes,
        };

        assert_eq!(
            verify_grant_set(&set, &root.root_public_sec1(), SEAT_A).unwrap_err(),
            GrantError::UnsupportedVersion,
            "production remains set-v1-only"
        );
        let verified = verify_grant_set_with_profiles(
            &set,
            &root.root_public_sec1(),
            SEAT_A,
            SET_TRANSITION,
            SUPPORTED_GRANT_PROFILES,
        )
        .expect("transition set registry accepts v2 without changing record support");
        assert_eq!(verified.profile(), SET_V2);
        assert_eq!(verified.records().len(), 1);
        assert_eq!(
            verified.records()[0].profile(),
            GRANT_SSH_ADMISSION_PROFILE_V1
        );
    }

    #[test]
    fn accepted_set_profiles_can_outlive_their_mint_window() {
        const SET_V2_LABEL: &[u8] = b"proxenos-grant-set-v2\0";
        const SET_V2: GrantSetProfile = GrantSetProfile {
            format_version: 2,
            domain_label: SET_V2_LABEL,
            signature_suite: GrantSignatureSuite::P256EcdsaSha256Fixed64,
        };
        const ACCEPTED: &[GrantSetProfile] = &[GRANT_SET_PROFILE_V1, SET_V2];

        let root = MeshRoot::generate();
        let v1 = root
            .sign_grant_set(GRANT_SET_PROFILE_V1, 1, NOW, None, None, vec![])
            .expect("production launch profile signs");
        assert_eq!(
            verify_grant_set_with_profiles(
                &v1,
                &root.root_public_sec1(),
                SEAT_A,
                ACCEPTED,
                SUPPORTED_GRANT_PROFILES,
            )
            .expect("legacy set stays accepted")
            .profile(),
            GRANT_SET_PROFILE_V1
        );
        let v1_signing_bytes = grant_signing_message(
            GRANT_SET_PROFILE_V1.signature_suite(),
            GRANT_SET_PROFILE_V1.domain_label(),
            &v1.payload,
        );
        assert_eq!(
            assemble_grant_set_with_profiles(
                GRANT_SET_PROFILE_V1,
                v1_signing_bytes,
                v1.root_sig,
                ACCEPTED,
            )
            .expect("assembly accepts every reader-supported set profile")
            .payload,
            v1.payload
        );

        assert_eq!(
            sign_grant_set_with_profiles(
                &root,
                GRANT_SET_PROFILE_V1,
                2,
                NOW,
                None,
                None,
                vec![],
                ACCEPTED,
                SET_V2,
            ),
            Err(GrantError::ProfileNotMintCurrent)
        );
        assert_eq!(
            grant_set_signing_bytes_with_profiles(
                GRANT_SET_PROFILE_V1,
                2,
                NOW,
                None,
                None,
                vec![],
                &root.root_public_sec1(),
                ACCEPTED,
                SET_V2,
            ),
            Err(GrantError::ProfileNotMintCurrent)
        );

        let v2 = sign_grant_set_with_profiles(
            &root,
            SET_V2,
            2,
            NOW,
            None,
            None,
            vec![],
            ACCEPTED,
            SET_V2,
        )
        .expect("new current set profile signs");
        assert_eq!(
            verify_grant_set_with_profiles(
                &v2,
                &root.root_public_sec1(),
                SEAT_A,
                ACCEPTED,
                SUPPORTED_GRANT_PROFILES,
            )
            .expect("new set profile verifies")
            .profile(),
            SET_V2
        );
    }
}
