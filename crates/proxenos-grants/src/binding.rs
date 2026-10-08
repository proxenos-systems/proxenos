// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Per-class binding codecs and their partial orders (ADR 0029 decision 3).
//!
//! A binding is the field that says what a grant actually authorizes.
//! `proxenos-mesh-cert` carries it as opaque bytes inside the signed record;
//! this module owns what those bytes mean. Three properties are load-bearing,
//! and each exists because of a specific way the approval could otherwise be
//! subverted:
//!
//! **1. Every field is structured and renderable.** The signing device shows
//! the operator a per-class row for each dimension and diffs it against its
//! baseline. A binding the phone could not decompose would leave the approval
//! screen reading "an ssh-admission grant for seat X, 90 days" — a *category*,
//! not a decision — and a compromised composer could swap `mac-dev → odin-dev`
//! for `mac-dev → every-seat` behind an identical screen. The composer is
//! untrusted by design (Principle 17), so the human is the only control it
//! cannot route around.
//!
//! **2. Canonical bytes, checked on the way in.** [`decode_binding`] decodes,
//! re-encodes, and requires byte-equality. prost drops unknown tags silently,
//! so without this a composer could append a field the phone never renders and
//! the human never sees, riding inside the signature forever — the same defect
//! one level down. The check also pins set ordering and varint minimality, so
//! the bytes a phone produces from rendered fields are the bytes a verifier
//! decodes.
//!
//! Note precisely what that check does NOT buy, because the obvious reading is
//! wrong: prost omits any field sitting at its proto3 default, so a v2 message
//! whose appended fields are all default-valued encodes **byte-identically to
//! v1** and passes the v1 canonical check unchanged. Only a *non-default*
//! append refuses. The canonical check is therefore not a backstop against
//! forgetting to bump the label — **binding evolution is a new per-class label,
//! unconditionally**, and that discipline is the only thing enforcing it.
//!
//! **3. Wildcards are affirmative bits, never emptiness.** Every dimension that
//! can mean "any" carries its own `any_*` flag, and a set is either non-empty or
//! its flag is set — never both, never neither. Under an empty-means-any
//! encoding, deleting the last member of `users` renders as a deletion, which
//! reads as *narrowing* on every diff surface humans use, while signing the
//! maximal widening of that dimension. As a bit, the same change renders as a
//! value change.

use std::collections::BTreeSet;
use std::net::Ipv6Addr;

use prost::Message;
use proxenos_mesh_cert::{
    GRANT_INFERENCE_EGRESS_PROFILE_V1, GRANT_PRIVILEGED_COMMAND_PROFILE_V1,
    GRANT_SSH_ADMISSION_PROFILE_V1, GRANT_SSH_SIGNING_PROFILE_V1, GrantProfile,
};

use crate::{GrantClass, GrantsError};

/// Maximum bytes in any single string inside a binding.
pub const BINDING_MAX_STRING_BYTES: usize = 128;

/// Maximum rows one binding may put on an approval screen, summed across every
/// set it contains. [`BINDING_MAX_SET_LEN`] bounds each dimension separately,
/// which for a multi-scope inference binding still allows the product — and a
/// grant nobody can finish reading is a grant nobody approved.
pub const BINDING_MAX_TOTAL_ROWS: usize = 256;

/// Maximum members in any one set inside a binding. Bounds what a verifier
/// iterates and what an approval screen must render — a set nobody can read is
/// a set nobody approved.
pub const BINDING_MAX_SET_LEN: usize = 64;

/// The append-only `kinds` vocabulary: an SSH userauth request.
pub const SIGN_KIND_USERAUTH: &str = "userauth";

/// The append-only `kinds` vocabulary: an SSHSIG (detached signature) request.
pub const SIGN_KIND_SSHSIG: &str = "sshsig";

/// The closed `kinds` vocabulary. **Closed, not open**: an unknown value is a
/// validation refusal rather than an inert member, so a typo cannot ship as a
/// grant that authorizes nothing, and a genuinely new kind arrives as a new
/// format version with new labels rather than as a word the approval screen
/// cannot explain.
pub const SIGN_KINDS: &[&str] = &[SIGN_KIND_USERAUTH, SIGN_KIND_SSHSIG];

/// The closed `request_classes` vocabulary — the capability-class discriminants
/// `proxenos-pools` already renders (`capability_class_str`). Closed for the
/// same reason as [`SIGN_KINDS`]; kept as strings so this crate keeps no pools
/// dependency on the verify path.
pub const REQUEST_CLASSES: &[&str] = &["small", "mid", "large", "frontier"];

/// The launch service vocabulary for [`SshAdmissionBindingV1::target_services`].
/// Exactly one entry today — the bridge fronts one loopback sshd — but the
/// dimension is present in v1 on purpose: a *checked* field meeting an unknown
/// value denies, whereas the same dimension appended once a second service
/// exists cannot be added in place at all.
///
/// Note the direction, because the record plane's rule is the opposite one and
/// borrowing it here reads backwards: a binding append does **not** fail open.
/// [`decode_binding`]'s re-encode byte-compare refuses a non-default append
/// outright ([`GrantsError::NonCanonicalBinding`]), and an all-default append
/// encodes byte-identically to v1 and is therefore invisible rather than
/// permissive. So the choice is the dimension in v1 or an admission-v2 label —
/// which is rule 2 in the module header: binding evolution is unconditionally
/// a new per-class label.
pub const TARGET_SERVICES: &[&str] = &["ssh"];

/// Which seats may open an SSH stream to the seat this grant scopes.
///
/// The record's own `seat_device_uuid` is the target, so the binding never
/// restates it: two places naming the target could disagree, and the enforcing
/// seat already knows which seat it is.
#[derive(Clone, PartialEq, Message)]
pub struct SshAdmissionBindingV1 {
    /// The `device_uuid`s permitted to dial. Required non-empty — "any dialer"
    /// is deliberately inexpressible, so widening always means naming the seat
    /// that was added, on a line the approver reads.
    #[prost(string, repeated, tag = "1")]
    pub dialer_device_uuids: Vec<String>,
    /// Which services on the target the dial may reach. Required non-empty; see
    /// [`TARGET_SERVICES`].
    #[prost(string, repeated, tag = "2")]
    pub target_services: Vec<String>,
}

/// Which signing operations an ssh-agent broker may perform on this seat.
///
/// The dimensions split along the two questions a signature answers: *who asked*
/// (requester) and *what it authorizes* (key, kind, destination).
#[derive(Clone, PartialEq, Message)]
pub struct SshSigningBindingV1 {
    /// Whether the enforcing seat may request signatures for itself. A
    /// structural bit rather than a reserved `"self"` string — chosen when
    /// members were operator-typed names any sentinel could collide with.
    /// The canonical UUID grammar (ADR 0030) has since made a sentinel
    /// inexpressible in the set, which retires the collision argument and
    /// leaves the bit as the simpler shape regardless.
    #[prost(bool, tag = "1")]
    pub allow_self_requester: bool,
    /// Peer seats permitted to request signatures. At least one of this and
    /// [`Self::allow_self_requester`] must be set: without a requester
    /// dimension, membership alone would be the scope once the agent is a mesh
    /// tenant, so "any requester" must never be the default.
    #[prost(string, repeated, tag = "2")]
    pub requester_device_uuids: Vec<String>,
    /// The signing keys this grant covers, as OpenSSH `SHA256:<43 base64
    /// chars>` fingerprints. Required non-empty. The grammar is enforced, since
    /// a variant spelling (padded, `MD5:`, hex) would match no key — a rendered
    /// line that authorizes nothing.
    #[prost(string, repeated, tag = "3")]
    pub key_fingerprints: Vec<String>,
    /// Which request kinds are covered — see [`SIGN_KINDS`]. Required non-empty.
    #[prost(string, repeated, tag = "4")]
    pub kinds: Vec<String>,
    /// Any remote username (userauth only).
    #[prost(bool, tag = "5")]
    pub any_user: bool,
    /// The remote usernames covered (userauth only).
    #[prost(string, repeated, tag = "6")]
    pub users: Vec<String>,
    /// Any destination host, provided the destination was proved.
    #[prost(bool, tag = "7")]
    pub any_destination: bool,
    /// The destination host keys covered, as `SHA256:…` fingerprints (userauth
    /// only). **A host key, never a hostname** — the wire protocol carries no
    /// hostname, so a hostname dimension would name a field the enforcement
    /// point synthesizes.
    #[prost(string, repeated, tag = "8")]
    pub dest_hostkey_fingerprints: Vec<String>,
    /// Whether requests carrying **no** proved destination are covered
    /// (userauth only).
    ///
    /// Separate from [`Self::any_destination`] because "any host" and "hosts I
    /// cannot identify" are different authorizations. Pre-8.9 clients send
    /// plain `publickey` with no host key at all; without this bit, refusing
    /// them would require enumerating every host, and permitting any host would
    /// silently permit the unidentifiable ones too.
    #[prost(bool, tag = "9")]
    pub allow_unbound_destination: bool,
    /// The SSHSIG namespaces covered (sshsig only) — e.g. `git`. SSHSIG opens
    /// no session, so it has no destination to bind; the namespace is the only
    /// handle.
    #[prost(string, repeated, tag = "10")]
    pub sshsig_namespaces: Vec<String>,
}

/// One provider and the models it covers.
#[derive(Clone, PartialEq, Message)]
pub struct ProviderScopeV1 {
    /// The backend-kind discriminant (`anthropic`, `openai`, `openai_compatible`,
    /// …). Equality-matched and deliberately **open** vocabulary — a new backend
    /// kind must not require a grant format bump, and an unknown value simply
    /// matches nothing.
    #[prost(string, tag = "1")]
    pub provider: String,
    /// Any endpoint of this provider kind.
    ///
    /// An affirmative bit, like every other wildcard in this family, and for
    /// the reason the module docs give: an emptiness-wildcard widens by
    /// DELETION. A scope pinned to `api.groq.com` whose host field is merely
    /// cleared renders on an approval diff as a field being emptied — which
    /// reads as narrowing — while the signed authorization becomes "every
    /// openai-compatible endpoint", including one the attacker runs. As a bit,
    /// the same widening is a visible `false → true` flip.
    #[prost(bool, tag = "2")]
    pub any_endpoint_host: bool,
    /// The single endpoint host this scope is limited to.
    ///
    /// Aggregator kinds need this: `openai_compatible` covers Cerebras, Groq,
    /// Together and OpenRouter, distinguished ONLY by endpoint URL, so without
    /// it one string authorizes every such account the seat holds. Two hosts of
    /// the same provider are two scopes, each with its own model set — which is
    /// also what keeps the approval screen one row per thing authorized.
    #[prost(string, tag = "3")]
    pub endpoint_host: String,
    /// Any model from this provider.
    #[prost(bool, tag = "4")]
    pub any_model: bool,
    /// The model identifiers covered for this provider.
    #[prost(string, repeated, tag = "5")]
    pub models: Vec<String>,
}

/// Which hosted inference this seat may spend on. The request budget is the
/// record's `use_count`, at one use per dispatched request.
#[derive(Clone, PartialEq, Message)]
pub struct InferenceEgressBindingV1 {
    /// The providers covered, each carrying its own model set. Required
    /// non-empty.
    ///
    /// Per-provider rather than a flat provider set × model set: the flat form
    /// renders to an approver as a pairing while authorizing every model
    /// through every provider — so `{anthropic, openai_compatible} ×
    /// {claude-x}` would permit reaching a Claude model *through an
    /// aggregator*, which is not what the screen appeared to say.
    #[prost(message, repeated, tag = "1")]
    pub provider_scopes: Vec<ProviderScopeV1>,
    /// Any request class.
    #[prost(bool, tag = "2")]
    pub any_request_class: bool,
    /// The request classes covered — see [`REQUEST_CLASSES`]. Class semantics
    /// are DYNAMIC by ratified decision (phase-1 PRD, 2026-08-10): a class
    /// resolves against the seat's live model-class table at request time, so
    /// the model dimension is what bounds a grant over time. The composer's
    /// default shape is explicit models ∩ classes, and the phone renders the
    /// `any_model` + class-constrained shape as a distinct dynamic-pointer
    /// row, never a plain model list.
    #[prost(string, repeated, tag = "3")]
    pub request_classes: Vec<String>,
}

/// A decoded, validated binding — one variant per class with a codec.
/// `privileged-command` is a registered class with no codec (ADR 0029 decision
/// 8): it is a citizen of the model so its arrival is not a format change, and
/// no enforcement point consumes it, so a minted one authorizes nothing.
#[derive(Clone, PartialEq, Debug)]
pub enum Binding {
    /// See [`SshAdmissionBindingV1`].
    SshAdmissionV1(SshAdmissionBindingV1),
    /// See [`SshSigningBindingV1`].
    SshSigningV1(SshSigningBindingV1),
    /// See [`InferenceEgressBindingV1`].
    InferenceEgressV1(InferenceEgressBindingV1),
}

/// Reject codepoints that make a rendered approval line lie about itself:
/// controls (which can truncate or restart a line), line/paragraph separators,
/// and format/default-ignorable characters that let one member visually
/// impersonate another or hide inside it. The approval screen is a security
/// surface, so what can appear on it is part of the format.
/// Whether a parsed request string obeys the same scalar rule as a signed
/// grant field. Consumers use this before matching wildcard grant dimensions
/// or storing untrusted context in audit; the signed-format rule has one owner.
pub fn request_string_is_renderable(s: &str) -> bool {
    proxenos_mesh_cert::grant_v1_string_has_allowed_scalars(s)
}

fn check_renderable(s: &str) -> Result<(), GrantsError> {
    if request_string_is_renderable(s) {
        Ok(())
    } else {
        Err(GrantsError::MalformedBinding)
    }
}

/// A set that is sorted, deduplicated, bounded, non-empty-if-required, and whose
/// members are non-empty, renderable, and within the string ceiling.
fn check_set(set: &[String], required: bool) -> Result<(), GrantsError> {
    if required && set.is_empty() {
        return Err(GrantsError::EmptyRequiredDimension);
    }
    if set.len() > BINDING_MAX_SET_LEN {
        return Err(GrantsError::SetTooLarge);
    }
    for (i, s) in set.iter().enumerate() {
        if s.is_empty() || s.len() > BINDING_MAX_STRING_BYTES {
            return Err(GrantsError::MalformedBinding);
        }
        check_renderable(s)?;
        // Sorted and strictly increasing: the canonical form. Encoding a set in
        // any other order would produce different signed bytes for the same
        // authorization, which would make the committed vectors meaningless and
        // give a composer a channel the approval screen cannot show.
        if i > 0 && set[i - 1].as_str() >= s.as_str() {
            return Err(GrantsError::NonCanonicalBinding);
        }
    }
    Ok(())
}

/// The device-uuid dimensions ([`SshAdmissionBindingV1::dialer_device_uuids`],
/// [`SshSigningBindingV1::requester_device_uuids`]) carry ADR 0030 decision 10's
/// canonical UUID grammar per element, on top of the shared set rules — which
/// stay exactly as they are for every other string dimension (decision 11:
/// the frozen scalar rule's duty shrinks here, the rule itself is untouched).
/// A sibling of [`check_set`] rather than a change to it because
/// [`check_wildcard`] funnels the genuinely free-form dimensions through the
/// same set checker.
fn check_uuid_set(set: &[String], required: bool) -> Result<(), GrantsError> {
    check_set(set, required)?;
    for s in set {
        if !proxenos_mesh_cert::is_canonical_device_uuid(s) {
            return Err(GrantsError::MalformedBinding);
        }
    }
    Ok(())
}

/// An "any" flag and its set are mutually exclusive and jointly exhaustive:
/// exactly one of them carries the dimension.
fn check_wildcard(any: bool, set: &[String]) -> Result<(), GrantsError> {
    match (any, set.is_empty()) {
        (true, true) => Ok(()),
        (false, false) => check_set(set, true),
        // `any` with members: ambiguous — the members would read as a limit
        // while authorizing everything.
        (true, false) => Err(GrantsError::MalformedBinding),
        // Neither: authorizes nothing, so it is a puzzle grant rather than a
        // narrow one. Refused at the source (the ZeroUseCount principle).
        (false, true) => Err(GrantsError::EmptyRequiredDimension),
    }
}

fn base64_value(c: u8) -> Option<u8> {
    match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// An OpenSSH SHA-256 fingerprint: `SHA256:` + the canonical 43-character
/// unpadded Base64 encoding of exactly 32 bytes.
fn check_fingerprint(fp: &str) -> Result<(), GrantsError> {
    let Some(b64) = fp.strip_prefix("SHA256:") else {
        return Err(GrantsError::MalformedFingerprint);
    };
    if b64.len() != 43
        || !b64.bytes().all(|c| base64_value(c).is_some())
        // Thirty-two bytes leave four data bits in the final sextet. Its two
        // unused low bits must be zero; accepting other values would admit
        // alternate spellings that OpenSSH will never emit.
        || base64_value(b64.as_bytes()[42]).is_none_or(|v| v & 0b11 != 0)
    {
        return Err(GrantsError::MalformedFingerprint);
    }
    Ok(())
}

fn check_vocabulary(values: &[String], vocabulary: &[&str]) -> Result<(), GrantsError> {
    for v in values {
        if !vocabulary.contains(&v.as_str()) {
            return Err(GrantsError::UnknownVocabularyValue);
        }
    }
    Ok(())
}

impl SshAdmissionBindingV1 {
    fn validate(&self) -> Result<(), GrantsError> {
        check_uuid_set(&self.dialer_device_uuids, true)?;
        check_set(&self.target_services, true)?;
        check_vocabulary(&self.target_services, TARGET_SERVICES)
    }
}

impl SshSigningBindingV1 {
    fn validate(&self) -> Result<(), GrantsError> {
        // The requester dimension: at least one source, never "anyone".
        if !self.allow_self_requester && self.requester_device_uuids.is_empty() {
            return Err(GrantsError::EmptyRequiredDimension);
        }
        check_uuid_set(&self.requester_device_uuids, false)?;
        check_set(&self.key_fingerprints, true)?;
        for fp in &self.key_fingerprints {
            check_fingerprint(fp)?;
        }
        check_set(&self.kinds, true)?;
        check_vocabulary(&self.kinds, SIGN_KINDS)?;

        let userauth = self.covers_kind(SIGN_KIND_USERAUTH);
        let sshsig = self.covers_kind(SIGN_KIND_SSHSIG);

        if userauth {
            check_wildcard(self.any_user, &self.users)?;
            // A destination dimension that permits neither identified nor
            // unidentified destinations authorizes no userauth request at all.
            if !self.any_destination
                && self.dest_hostkey_fingerprints.is_empty()
                && !self.allow_unbound_destination
            {
                return Err(GrantsError::EmptyRequiredDimension);
            }
            if self.any_destination && !self.dest_hostkey_fingerprints.is_empty() {
                return Err(GrantsError::MalformedBinding);
            }
            check_set(&self.dest_hostkey_fingerprints, false)?;
            for fp in &self.dest_hostkey_fingerprints {
                check_fingerprint(fp)?;
            }
        } else if self.any_user
            || !self.users.is_empty()
            || self.any_destination
            || !self.dest_hostkey_fingerprints.is_empty()
            || self.allow_unbound_destination
        {
            // Dimensions governed by a kind the grant does not cover would
            // render as constraints that constrain nothing.
            return Err(GrantsError::MalformedBinding);
        }

        if sshsig {
            check_set(&self.sshsig_namespaces, true)?;
        } else if !self.sshsig_namespaces.is_empty() {
            return Err(GrantsError::MalformedBinding);
        }
        let rows = self.requester_device_uuids.len()
            + self.key_fingerprints.len()
            + self.kinds.len()
            + self.users.len()
            + self.dest_hostkey_fingerprints.len()
            + self.sshsig_namespaces.len();
        if rows > BINDING_MAX_TOTAL_ROWS {
            return Err(GrantsError::SetTooLarge);
        }
        Ok(())
    }

    fn covers_kind(&self, kind: &str) -> bool {
        self.kinds.iter().any(|k| k == kind)
    }
}

impl InferenceEgressBindingV1 {
    fn validate(&self) -> Result<(), GrantsError> {
        if self.provider_scopes.is_empty() {
            return Err(GrantsError::EmptyRequiredDimension);
        }
        if self.provider_scopes.len() > BINDING_MAX_SET_LEN {
            return Err(GrantsError::SetTooLarge);
        }
        for (i, scope) in self.provider_scopes.iter().enumerate() {
            if scope.provider.is_empty() || scope.provider.len() > BINDING_MAX_STRING_BYTES {
                return Err(GrantsError::MalformedBinding);
            }
            check_renderable(&scope.provider)?;
            // The scalar twin of check_wildcard: the bit and the host are
            // mutually exclusive and jointly exhaustive, so "any endpoint" is
            // never expressible as an absent field.
            match (scope.any_endpoint_host, scope.endpoint_host.is_empty()) {
                (true, true) => {}
                (false, false) => {
                    if scope.endpoint_host.len() > BINDING_MAX_STRING_BYTES {
                        return Err(GrantsError::MalformedBinding);
                    }
                    check_renderable(&scope.endpoint_host)?;
                }
                (true, false) => return Err(GrantsError::MalformedBinding),
                (false, true) => return Err(GrantsError::EmptyRequiredDimension),
            }
            // Canonical ordering across scopes, and one scope per (provider,
            // endpoint_host) so a model set is never split across two entries
            // the approval screen would show as unrelated rows.
            if i > 0 {
                let prev = &self.provider_scopes[i - 1];
                if (
                    prev.provider.as_str(),
                    prev.any_endpoint_host,
                    prev.endpoint_host.as_str(),
                ) >= (
                    scope.provider.as_str(),
                    scope.any_endpoint_host,
                    scope.endpoint_host.as_str(),
                ) {
                    return Err(GrantsError::NonCanonicalBinding);
                }
            }
            check_wildcard(scope.any_model, &scope.models)?;
        }
        check_wildcard(self.any_request_class, &self.request_classes)?;
        if !self.any_request_class {
            check_vocabulary(&self.request_classes, REQUEST_CLASSES)?;
        }
        let rows: usize = self.provider_scopes.len()
            + self
                .provider_scopes
                .iter()
                .map(|s| s.models.len())
                .sum::<usize>()
            + self.request_classes.len();
        if rows > BINDING_MAX_TOTAL_ROWS {
            return Err(GrantsError::SetTooLarge);
        }
        Ok(())
    }
}

/// The [`ProviderScopeV1::endpoint_host`] string a seat will actually match —
/// the arming-runbook §2 triple, applied compose-side:
///
/// 1. the URL's host only — never the scheme, path, or userinfo;
/// 2. lowercased;
/// 3. no port, and no brackets on an IPv6 literal.
///
/// So `https://API.Example.com:443/v1` and `API.Example.com` both yield
/// `api.example.com`, and `[::1]:8080` yields `::1`. `None` means no host is
/// derivable from `input` at all.
///
/// The compose-side twin of the daemon's `egress_endpoint_host`, which derives
/// the seat's side of the equality from the registered `endpoint_url`. Both go
/// through `url::Url`'s special host parser (an opaque host is re-derived
/// through it, below), on one IDNA backend and data set (the `idna_adapter`
/// edge in this crate's manifest, held in lockstep across every lock that
/// builds it by `scripts/check-lockfiles.sh`), so everything the parser
/// normalizes — IDNA to punycode, IPv4 forms to the dotted quad, IPv6
/// compression — is normalized identically on both sides by construction.
/// That parity is the whole point: a
/// one-character disagreement between the composed binding and the seat's
/// derivation is a silent, total hosted-inference outage that renders as a
/// perfectly correct grant on every screen that shows it.
///
/// A composer applies this **refuse-with-suggestion**: input that differs from
/// its own canonical form refuses with the canonical form as the fix, and the
/// suggestion is always a fixpoint of this function, so one correction ends
/// the loop.
///
/// Rule 2's explicit lowercase is REDUNDANT and kept deliberately, as in the
/// daemon twin: every output is the special host parser's, which case-folds
/// (IDNA mapping, IPv4/IPv6 serialization). Until future/0211 it was
/// load-bearing, because an opaque host kept its case through the parser;
/// that host is now re-derived instead. Dropping it would leave a rule this
/// doc states resting on a third-party normalization alone, so a splice
/// removing it survives — documented here, enforced upstream.
pub fn canonical_endpoint_host(input: &str) -> Option<String> {
    // A bare or bracketed IPv6 literal without a port. `url::Url` refuses the
    // bracketless form outright, so it is detected directly — but the URL
    // parser still SERIALIZES it, because its WHATWG text and `Ipv6Addr`'s
    // `Display` disagree on IPv4-mapped addresses, and the seat's side of the
    // equality is the URL parser's.
    let unbracketed = input
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(input);
    let rehosted;
    let url_input = if unbracketed.parse::<Ipv6Addr>().is_ok() {
        rehosted = format!("http://[{unbracketed}]");
        rehosted.as_str()
    } else if input.contains("://") {
        input
    } else {
        // Authority-shaped input (the common case: a bare host, perhaps with a
        // port or a stray path). A synthetic special scheme supplies the URL
        // shape so the parser applies its full host normalization.
        rehosted = format!("http://{input}");
        rehosted.as_str()
    };
    let url = url::Url::parse(url_input).ok()?;
    let host = url.host_str()?;
    // A non-special scheme's host is OPAQUE to the parser: kept percent-encoded,
    // with no IDNA, no IPv4 parse and no case folding, so its text is not what
    // the bare form of the same host derives — `a://¡` would suggest `%c2%a1`,
    // whose own canonical form is `xn--7a` (future/0211). Re-deriving it through
    // the authority arm gives every output one normalization, so every output
    // is a fixpoint. Verbatim, never percent-decoded first: the special parser
    // decodes once inside the host context, while a pre-decode would re-split
    // the authority (`a://evil%40good` would become host `good`). One level
    // deep: an opaque or bracketed-IPv6 host never contains `://`.
    if !url.is_special() {
        return canonical_endpoint_host(host);
    }
    Some(
        host.trim_start_matches('[')
            .trim_end_matches(']')
            .to_ascii_lowercase(),
    )
}

/// Decode and validate one record profile's binding bytes.
///
/// Dispatch is by the inseparable class/version profile, never by class alone.
/// The decode is **canonical**: the decoded message is re-encoded and compared
/// byte-for-byte with the input, so unknown tags, unsorted sets, and
/// non-minimal varints all refuse. See the module docs for why that matters
/// more than it looks — prost drops unknown tags silently, and the bytes are
/// covered by a human-approved signature.
pub fn decode_binding(profile: GrantProfile, bytes: &[u8]) -> Result<Binding, GrantsError> {
    fn canonical<M: Message + Default>(bytes: &[u8]) -> Result<M, GrantsError> {
        let decoded = M::decode(bytes).map_err(|_| GrantsError::MalformedBinding)?;
        if decoded.encode_to_vec() != bytes {
            return Err(GrantsError::NonCanonicalBinding);
        }
        Ok(decoded)
    }
    match profile {
        GRANT_SSH_ADMISSION_PROFILE_V1 => {
            let b: SshAdmissionBindingV1 = canonical(bytes)?;
            b.validate()?;
            Ok(Binding::SshAdmissionV1(b))
        }
        GRANT_SSH_SIGNING_PROFILE_V1 => {
            let b: SshSigningBindingV1 = canonical(bytes)?;
            b.validate()?;
            Ok(Binding::SshSigningV1(b))
        }
        GRANT_INFERENCE_EGRESS_PROFILE_V1 => {
            let b: InferenceEgressBindingV1 = canonical(bytes)?;
            b.validate()?;
            Ok(Binding::InferenceEgressV1(b))
        }
        // Registered, designed-only: no codec exists, so nothing can decode a
        // binding for it and no enforcement point can act on one.
        GRANT_PRIVILEGED_COMMAND_PROFILE_V1 => Err(GrantsError::ClassHasNoCodec),
        _ => Err(GrantsError::UnsupportedProfile),
    }
}

/// Encode a binding to its canonical bytes — the form a signing device produces
/// from the fields it rendered, and the only form [`decode_binding`] accepts.
///
/// **Canonicalizes and validates before encoding**, and returns an error rather
/// than bytes when the binding is not a legal one. Emitting bytes that
/// [`decode_binding`] would refuse is a genuinely dangerous shape: a composer
/// building a set in the operator's UI order gets bytes that the mint signs
/// happily (mint checks only the length ceiling), that a grant set carries, and
/// that then fail to decode at every enforcement point — surfacing much later as
/// `no_matching_grant`, a reason that points at the operator's policy rather
/// than at the encoder. The round trip is a contract, so this end enforces it.
pub fn encode_binding(binding: &Binding) -> Result<Vec<u8>, GrantsError> {
    let canonical = binding.canonicalized();
    canonical.validate()?;
    let bytes = match &canonical {
        Binding::SshAdmissionV1(b) => b.encode_to_vec(),
        Binding::SshSigningV1(b) => b.encode_to_vec(),
        Binding::InferenceEgressV1(b) => b.encode_to_vec(),
    };
    debug_assert!(
        decode_binding(canonical.profile(), &bytes).is_ok(),
        "encode_binding must never emit bytes decode_binding refuses"
    );
    Ok(bytes)
}

fn sorted_dedup(v: &[String]) -> Vec<String> {
    let mut out = v.to_vec();
    out.sort();
    out.dedup();
    out
}

/// `child ⊆ parent` for a wildcard-flagged dimension.
fn dim_leq(child_any: bool, child: &[String], parent_any: bool, parent: &[String]) -> bool {
    if parent_any {
        return true;
    }
    if child_any {
        return false;
    }
    let parent: BTreeSet<&str> = parent.iter().map(String::as_str).collect();
    child.iter().all(|c| parent.contains(c.as_str()))
}

/// Plain subset, for dimensions with no wildcard form.
fn set_leq(child: &[String], parent: &[String]) -> bool {
    let parent: BTreeSet<&str> = parent.iter().map(String::as_str).collect();
    child.iter().all(|c| parent.contains(c.as_str()))
}

impl Binding {
    /// The exact record profile whose binding grammar this value implements.
    pub fn profile(&self) -> GrantProfile {
        match self {
            Binding::SshAdmissionV1(_) => GRANT_SSH_ADMISSION_PROFILE_V1,
            Binding::SshSigningV1(_) => GRANT_SSH_SIGNING_PROFILE_V1,
            Binding::InferenceEgressV1(_) => GRANT_INFERENCE_EGRESS_PROFILE_V1,
        }
    }

    /// The same value with every set sorted and deduplicated — the canonical
    /// form. Callers assemble sets in whatever order suits them (a UI list, a
    /// config file); the canonical form is what gets signed.
    pub fn canonicalized(&self) -> Binding {
        match self {
            Binding::SshAdmissionV1(b) => Binding::SshAdmissionV1(SshAdmissionBindingV1 {
                dialer_device_uuids: sorted_dedup(&b.dialer_device_uuids),
                target_services: sorted_dedup(&b.target_services),
            }),
            Binding::SshSigningV1(b) => Binding::SshSigningV1(SshSigningBindingV1 {
                requester_device_uuids: sorted_dedup(&b.requester_device_uuids),
                key_fingerprints: sorted_dedup(&b.key_fingerprints),
                kinds: sorted_dedup(&b.kinds),
                users: sorted_dedup(&b.users),
                dest_hostkey_fingerprints: sorted_dedup(&b.dest_hostkey_fingerprints),
                sshsig_namespaces: sorted_dedup(&b.sshsig_namespaces),
                ..b.clone()
            }),
            Binding::InferenceEgressV1(b) => {
                let mut scopes: Vec<ProviderScopeV1> = b
                    .provider_scopes
                    .iter()
                    .map(|s| ProviderScopeV1 {
                        models: sorted_dedup(&s.models),
                        ..s.clone()
                    })
                    .collect();
                scopes.sort_by(|x, y| {
                    (&x.provider, x.any_endpoint_host, &x.endpoint_host).cmp(&(
                        &y.provider,
                        y.any_endpoint_host,
                        &y.endpoint_host,
                    ))
                });
                Binding::InferenceEgressV1(InferenceEgressBindingV1 {
                    provider_scopes: scopes,
                    request_classes: sorted_dedup(&b.request_classes),
                    ..b.clone()
                })
            }
        }
    }

    /// The same shape rules [`decode_binding`] enforces, callable before signing.
    pub fn validate(&self) -> Result<(), GrantsError> {
        match self {
            Binding::SshAdmissionV1(b) => b.validate(),
            Binding::SshSigningV1(b) => b.validate(),
            Binding::InferenceEgressV1(b) => b.validate(),
        }
    }

    /// The class this binding belongs to.
    pub fn class(&self) -> GrantClass {
        match self {
            Binding::SshAdmissionV1(_) => GrantClass::SshAdmission,
            Binding::SshSigningV1(_) => GrantClass::SshSigning,
            Binding::InferenceEgressV1(_) => GrantClass::InferenceEgress,
        }
    }

    /// `true` iff every operation `self` authorizes is also authorized by
    /// `parent` — the `Attenuable` order from `proxenos-capabilities` applied
    /// per class. Reflexive; cross-class pairs are never comparable.
    ///
    /// This is the predicate the mint comparison rests on, so it must be sound
    /// in one direction specifically: it may refuse a narrowing, but it must
    /// never admit a widening.
    ///
    /// The egress arm is a **preorder, not a partial order**: antisymmetry
    /// fails when an any-host scope absorbs a pinned-host sibling of the same
    /// provider (`A ≤ B ∧ B ≤ A` with `A ≠ B`). Never derive an equality
    /// check from `≤ ∧ ≥`.
    pub fn is_at_most_as_permissive_as(&self, parent: &Self) -> bool {
        match self {
            Binding::SshAdmissionV1(c) => match parent {
                Binding::SshAdmissionV1(p) => {
                    set_leq(&c.dialer_device_uuids, &p.dialer_device_uuids)
                        && set_leq(&c.target_services, &p.target_services)
                }
                Binding::SshSigningV1(_) | Binding::InferenceEgressV1(_) => false,
            },
            Binding::SshSigningV1(c) => match parent {
                Binding::SshSigningV1(p) => {
                    // Requester is PLAIN SUBSET, never a wildcard dimension.
                    // Treating an empty requester set as "any" would admit child
                    // {self:false, requesters:{A}} under parent {self:true,
                    // requesters:{}} — a child authorizing a peer the parent does
                    // not, passing as an attenuation.
                    if !(c.allow_self_requester <= p.allow_self_requester
                        && set_leq(&c.requester_device_uuids, &p.requester_device_uuids)
                        && set_leq(&c.key_fingerprints, &p.key_fingerprints)
                        && set_leq(&c.kinds, &p.kinds))
                    {
                        return false;
                    }
                    // Kind-scoped dimensions need NO special case, and that is a
                    // consequence of the encoding rather than luck. Validation pins
                    // every dimension governed by an uncovered kind to its bottom
                    // value (flag false, set empty), and bottom is ≤ everything
                    // under plain subset — so dropping a kind, the cheapest and
                    // most natural attenuation there is, stays a legal narrowing on
                    // its own.
                    //
                    // This is only true because wildcards are affirmative bits. Under
                    // an empty-means-any encoding the same child would read as
                    // "empty under a non-empty parent" and be REFUSED, which would
                    // make narrowing expensive and push operators toward broad,
                    // long-lived grants — the pressure the whole model is trying to
                    // avoid.
                    if !(dim_leq(c.any_user, &c.users, p.any_user, &p.users)
                        && dim_leq(
                            c.any_destination,
                            &c.dest_hostkey_fingerprints,
                            p.any_destination,
                            &p.dest_hostkey_fingerprints,
                        )
                        && c.allow_unbound_destination <= p.allow_unbound_destination
                        && set_leq(&c.sshsig_namespaces, &p.sshsig_namespaces))
                    {
                        return false;
                    }
                    true
                }
                Binding::SshAdmissionV1(_) | Binding::InferenceEgressV1(_) => false,
            },
            Binding::InferenceEgressV1(c) => match parent {
                Binding::InferenceEgressV1(p) => {
                    let scopes_leq = c.provider_scopes.iter().all(|cs| {
                        p.provider_scopes.iter().any(|ps| {
                            ps.provider == cs.provider
                                // A parent scoped to "any endpoint of this kind"
                                // covers a child that named one; the reverse widens.
                                && (ps.any_endpoint_host
                                    || (!cs.any_endpoint_host
                                        && ps.endpoint_host == cs.endpoint_host))
                                && dim_leq(cs.any_model, &cs.models, ps.any_model, &ps.models)
                        })
                    });
                    scopes_leq
                        && dim_leq(
                            c.any_request_class,
                            &c.request_classes,
                            p.any_request_class,
                            &p.request_classes,
                        )
                }
                Binding::SshAdmissionV1(_) | Binding::SshSigningV1(_) => false,
            },
        }
    }
}

// `base64_value` is private, and `check_fingerprint` — its only caller — only
// ever consults the LAST character's return value, only through its low two
// bits (the pad-bit check). For the digit branch specifically, `c - b'0'`
// and a `-`→`+` mutant's `c + b'0'` differ by exactly 96 (2 * b'0'), a
// multiple of 4 — so the mutant's mod-4 residue is IDENTICAL to the correct
// one for every digit character, making it invisible to any test that only
// observes pad bits. Pinning the exact value, not just its residue, needs a
// direct call — the one legal destination for a private fn's survivor.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_value_maps_every_alphabet_character_to_its_exact_position() {
        let alphabet: Vec<u8> = (b'A'..=b'Z')
            .chain(b'a'..=b'z')
            .chain(b'0'..=b'9')
            .chain(*b"+/")
            .collect();
        assert_eq!(alphabet.len(), 64);
        for (expected, &c) in alphabet.iter().enumerate() {
            assert_eq!(
                base64_value(c),
                Some(expected as u8),
                "{} must map to base64 position {expected}",
                c as char
            );
        }
        for c in [b'!', b'=', b' ', b'-', b'_', 0u8, 255u8] {
            assert_eq!(
                base64_value(c),
                None,
                "{} must not be a base64 character",
                c as char
            );
        }
    }
}
