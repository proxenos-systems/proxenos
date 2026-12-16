// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Every refusal's text, against the iOS app's own output.
//!
//! The expected strings were printed by Swift 6.4.2 from
//! `CeremonyRequestError.errorDescription` (`CeremonyRequest.swift` at
//! origin/main f69999aa) with the arguments shown, on 2026-12-16, and pasted
//! here unedited: the approver reads these words, so a transcription slip
//! in the port fails this table.

use proxenos_root_ceremony::{MalformedKind, RequestError};

fn s(text: &str) -> String {
    text.to_owned()
}

#[test]
fn every_refusal_reads_as_ios_writes_it() {
    let rows = [
        (
            RequestError::Unversioned,
            r#"The request carries no version — refusing to guess its format."#,
        ),
        (
            RequestError::UnsupportedVersion(3),
            r#"Unknown request version 3 (this app understands version 5; versions 1–4 are refused — regenerate the request with a current composer)."#,
        ),
        (
            RequestError::MissingCeremonyId,
            r#"The request carries no ceremony_id — every ceremony needs a fresh one."#,
        ),
        (
            RequestError::MissingInstalledEpoch,
            r#"The request carries no installed_epoch — version 5 requires the fleet's installed epoch (the anti-rollback floor); the composer is stale."#,
        ),
        (
            RequestError::MissingExisting,
            r#"The request carries no existing key — version 5 requires it (an EMPTY list is legitimate; a missing key is a stale composer)."#,
        ),
        (
            RequestError::MissingNew,
            r#"The request carries no new key — version 5 requires it (an EMPTY list is legitimate; a missing key is a stale composer)."#,
        ),
        (RequestError::Empty, r#"The request contains no members."#),
        (
            RequestError::NonCanonicalExistingUuid(s("U")),
            r#"Existing member “U” is not a canonical device UUID (36 bytes, lowercase hex, 8-4-4-4-12) — an existing entry must name an enrolled identity exactly."#,
        ),
        (
            RequestError::DuplicateUuid(s("U")),
            r#"Existing member “U” appears more than once."#,
        ),
        (
            RequestError::NewCarriesUuid(s("L")),
            r#"New member “L” carries a uuid — a new member cannot select its own identity; this phone allocates it at approval. The composer is broken or hostile."#,
        ),
        (
            RequestError::BadPetname(s("L"), s("R")),
            r#"New member “L” has an unacceptable proposed petname (R)."#,
        ),
        (
            RequestError::BadEndpointId(s("L")),
            r#"Member “L” has a malformed endpoint_id (expected 32 bytes of hex)."#,
        ),
        (
            RequestError::DuplicateEndpointId(s("L")),
            r#"Member “L” repeats another member's endpoint_id."#,
        ),
        (
            RequestError::BadCapabilityKey(s("L")),
            r#"Member “L” has a malformed capability_pubkey (expected 32 bytes of hex)."#,
        ),
        (
            RequestError::CapabilityEqualsEndpoint(s("L")),
            r#"Member “L” reuses its endpoint_id as its capability_pubkey — the key slots must stay distinct."#,
        ),
        (
            RequestError::DuplicateCapabilityKey(s("L")),
            r#"Member “L” repeats another member's capability_pubkey."#,
        ),
        (
            RequestError::MissingRelays,
            r#"The request carries no relays key — version 5 requires it (an EMPTY list is the explicit LAN-only posture; a missing key is a stale composer)."#,
        ),
        (
            RequestError::BadRelayEntry(2, s("R")),
            r#"Relay entry 2 is refused: R."#,
        ),
        (
            RequestError::MissingGrants,
            r#"The request carries no grants key — version 5 requires it (a ceremony that leaves the grant plane untouched STATES {"op":"none"}; a missing key is a stale composer)."#,
        ),
        (
            RequestError::MissingGrantOp,
            r#"The grants block carries no op — the discriminant is required and closed, never null, never absence-as-meaning."#,
        ),
        (
            RequestError::UnknownGrantOp(s("O")),
            r#"Unknown grants op “O” — this app understands “none” and “replace” only."#,
        ),
        (
            RequestError::GrantSeqSmuggled(s("C")),
            r#"C carries “seq” — the SIGNER owns the sequence (this phone signs its own lastSignedSeq + 1); a composer carrying one is broken or hostile."#,
        ),
        (
            RequestError::GrantIssuedAtSmuggled(s("C")),
            r#"C carries an issued-at field — this phone stamps its own clock; a composer carrying one is broken or hostile."#,
        ),
        (
            RequestError::GrantScopeSmuggled(s("C")),
            r#"C carries “scope_device_uuid” — one set per fleet is the composed default; a scoped set cannot be composed through this rail."#,
        ),
        (
            RequestError::GrantsUnknownField(s("C"), s("K")),
            r#"C carries an unknown field “K” — a field the approval screen never shows must not ride into a signature."#,
        ),
        (
            RequestError::GrantsMissingField(s("C"), s("K")),
            r#"C carries no “K” — the field is required."#,
        ),
        (
            RequestError::BadGrantId(s("I"), s("R")),
            r#"Grant id “I” is not canonical (R) — ids are the ledger key and the revocation reference."#,
        ),
        (
            RequestError::DuplicateGrantId(s("I")),
            r#"Grant id “I” appears more than once — ids are the ledger key, so a duplicate refuses the whole import."#,
        ),
        (
            RequestError::UnknownGrantClass(s("G"), s("K")),
            r#"Grant “G” names unknown class “K”."#,
        ),
        (
            RequestError::GrantClassHasNoCodec(s("G")),
            r#"Grant “G” names class “privileged-command”, which has no binding codec — nothing to render means nothing a human can approve."#,
        ),
        (
            RequestError::NonCanonicalGrantSubject(s("G"), s("V")),
            r#"Grant “G” subject_user “V” is not a canonical UUID."#,
        ),
        (
            RequestError::NonCanonicalGrantSeat(s("G"), s("V")),
            r#"Grant “G” seat_device_uuid “V” is not a canonical UUID."#,
        ),
        (
            RequestError::BadGrantWindow(s("G"), s("R")),
            r#"Grant “G” has an unacceptable validity window: R."#,
        ),
        (
            RequestError::ZeroGrantUseCount(s("G")),
            r#"Grant “G” has use_count 0 — a zero-use grant authorizes nothing; omit the field for unbounded."#,
        ),
        (
            RequestError::UseCountBeyondBudgetRange(s("G")),
            r#"Grant “G” has a use_count beyond the 32-bit budget range."#,
        ),
        (
            RequestError::MissingHumanInLoop(s("G")),
            r#"Grant “G” carries no human_in_loop — the mark is required and never defaulted (an absent mark reading as auto-allow would be the fail-open direction)."#,
        ),
        (
            RequestError::MalformedBinding(s("G"), s("R")),
            r#"Grant “G” has a malformed binding: R."#,
        ),
        (
            RequestError::EmptyBindingDimension(s("G"), s("F")),
            r#"Grant “G” binding dimension “F” names nothing — wildcards are affirmative bits, so an empty required dimension authorizes nothing (a puzzle grant, refused at the source)."#,
        ),
        (
            RequestError::BindingSetTooLarge(s("G"), s("F")),
            r#"Grant “G” binding set “F” exceeds the ceiling — a set nobody can read is a set nobody approved."#,
        ),
        (
            RequestError::UnsortedBindingSet(s("G"), s("F")),
            r#"Grant “G” binding set “F” is not sorted strictly ascending — this phone refuses rather than sorts, so the rows the approver reads are byte-identical to what the crate signs."#,
        ),
        (
            RequestError::AmbiguousWildcard(s("G"), s("F")),
            r#"Grant “G” sets the “any” bit on “F” while also naming members — the members would read as a limit while authorizing everything."#,
        ),
        (
            RequestError::BadFingerprint(s("G"), s("SHA256:0123456789012345678901234567")),
            r#"Grant “G” carries a malformed key fingerprint “SHA256:01234567890123456…” — expected SHA256: plus 43 unpadded base64 characters."#,
        ),
        (
            RequestError::BadEndpointHost(s("G"), s("R")),
            r#"Grant “G” endpoint_host fails the composition triple: R. A one-character disagreement with the seat's derivation is a silent, total hosted-inference outage."#,
        ),
        (
            RequestError::IntegerNotJsonSafe(s("C"), s("F")),
            r#"C field “F” exceeds 2^53−1 — not exactly representable in a JSON number, so two readers could disagree."#,
        ),
        (
            RequestError::TooManyGrantRecords(1025),
            r#"The grants block carries 1025 records — over the 1024-record set ceiling."#,
        ),
        (
            RequestError::ZeroRefreshInterval,
            r#"refresh_interval_secs is 0 — a zero cadence declares every set stale at birth; omit the field for no declared cadence."#,
        ),
        (
            RequestError::TooManyBindingRows(s("G")),
            r#"Grant “G” would put more than 256 rows on the approval screen — a grant nobody can finish reading is a grant nobody approved."#,
        ),
    ];
    for (error, expected) in rows {
        assert_eq!(error.to_string(), expected, "{error:?}");
    }
}

/// This crate's own texts: Foundation's two `DecodingError` sentences (what
/// the iOS sheet shows for a malformed file), and the two refusals iOS does
/// not have.
#[test]
fn the_crate_own_refusals_read_as_written() {
    let rows = [
        (
            RequestError::Malformed {
                kind: MalformedKind::Missing,
                path: s("x"),
            },
            "The data couldn’t be read because it is missing.",
        ),
        (
            RequestError::Malformed {
                kind: MalformedKind::Format,
                path: s("x"),
            },
            "The data couldn’t be read because it isn’t in the correct format.",
        ),
        (
            RequestError::RepeatedKey(s("version")),
            "The request names the key “version” twice in one object — every key must \
             appear once, so every reader sees the same value.",
        ),
        (
            RequestError::MintRefusesGrant(s("g"), s("malformed grant binding")),
            "Grant “g” is refused by the signing rules (malformed grant binding) — this \
             phone shows only what it can sign.",
        ),
    ];
    for (error, expected) in rows {
        assert_eq!(error.to_string(), expected, "{error:?}");
    }
}
