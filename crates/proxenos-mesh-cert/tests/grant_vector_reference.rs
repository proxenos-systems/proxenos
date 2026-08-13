// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The A3 independent derivation (`tests/vectors/README.md` §"Provenance and
//! regeneration boundary"): every grant golden-vector byte re-derived from the
//! manifest's tag/type/value tables with handwritten protobuf construction,
//! compared byte-for-byte against the committed files, with every valid
//! signature independently reconstructed (RFC 6979 is deterministic) and
//! verified — and §"The canonical wire language" implemented with a
//! hand-rolled reader, because a conforming verifier both decodes and scans.
//!
//! ISOLATION IS THE POINT, and it is structural: this file is its own test
//! binary (deliberately exempt from the macOS test-binary consolidation) and
//! imports no `prost`, no generated schema, no project message type, and no
//! project codec. `p256` appears only to sign/verify bytes this file derived
//! independently. The production scan walks bytes with prost's own reader
//! helpers; this one may not — a scan borrowing that reader cannot catch a
//! bug in that reader — so varint READING is hand-rolled and rule 1
//! (minimality) is checked by measuring the consumed length against the
//! minimal length of the recovered value.
//!
//! Binding values are cross-crate opaque INPUTS (the committed files in
//! `../proxenos-grants/tests/vectors/`), read byte-for-byte and never
//! reconstructed — this binary must not know what a binding means.

use p256::ecdsa::signature::{Signer, Verifier};
use p256::ecdsa::{Signature, SigningKey, VerifyingKey};
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// Manifest literals (tests/vectors/README.md §"A3 grant-vector manifest").
// Transcribed from the manifest tables, NOT from any project constant.
// ---------------------------------------------------------------------------

/// The vector signing scalar — test-only, deliberately public (the manifest
/// spells its exact bytes).
const VECTOR_SIGNING_SCALAR: [u8; 32] = [
    0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10,
    0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f, 0x20,
];

const ADMISSION_LABEL: &[u8] = b"proxenos-grant-ssh-admission-v1\0";
const SIGNING_LABEL: &[u8] = b"proxenos-grant-ssh-signing-v1\0";
const EGRESS_LABEL: &[u8] = b"proxenos-grant-inference-egress-v1\0";
const SET_LABEL: &[u8] = b"proxenos-grant-set-v1\0";

const SUBJECT_USER: &str = "abcdef01-2345-4678-9abc-def012345678";
const SEAT: &str = "00000000-0000-4000-8000-0000000000da";
const NOT_BEFORE: u64 = 1_800_000_000;
const EXPIRES_AT: u64 = 1_800_003_600;
const SET_SEQ: u64 = 23;
const SET_ISSUED_AT: u64 = 1_800_000_123;
const SET_REFRESH_SECS: u64 = 86_400;

/// Field 1000, wire type 2, three-byte body — appended verbatim by both
/// unknown-field stems (inside the nested admission record's signed payload
/// and at the end of the outer set's signed payload).
const UNKNOWN_FIELD_SUFFIX: [u8; 6] = [0xC2, 0x3E, 0x03, 0xAA, 0xBB, 0xCC];

/// The exact field-1 bytes of both max-version payloads: tag 1 followed by
/// canonical protobuf `u32::MAX`.
const VERSION_MAX_FIELD1: [u8; 6] = [0x08, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F];

/// The four bytes the duplicated-tag mutant appends after its tag-8 field:
/// tag 10 twice, `false` then `true` (rule 5 — first-wins and last-wins
/// parsers disagree).
const DUPLICATED_TAG_SUFFIX: [u8; 4] = [0x50, 0x00, 0x50, 0x01];

/// The undecodable-record stem's wrapper body: well-framed at set tag 4, but
/// inside it wrapper tag 1's length prefix claims five bytes with one present
/// — the exact truncation an eager recursive container decode fails on.
const UNDECODABLE_WRAPPER_BODY: [u8; 3] = [0x0A, 0x05, 0x78];

// ---------------------------------------------------------------------------
// File locations.
// ---------------------------------------------------------------------------

/// The committed mesh-cert vector directory. The DEFAULT tests read from
/// here unconditionally — no environment variable can redirect the default
/// gate away from the committed contract (the Sol review's hardening).
/// `PROXENOS_GRANT_VECTOR_DIR` is honoured only by the two `#[ignore]`d
/// arms: the one-shot frozen writer's target, and
/// `reconcile_staged_candidates`, the staging validation entry point.
fn committed_vectors_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/vectors")
}

/// The staged-candidate directory — `PROXENOS_GRANT_VECTOR_DIR`, REQUIRED
/// (staging against the committed directory would be a tautology).
fn staged_dir() -> PathBuf {
    PathBuf::from(
        std::env::var_os("PROXENOS_GRANT_VECTOR_DIR")
            .expect("PROXENOS_GRANT_VECTOR_DIR must point at the staged candidates"),
    )
}

/// A committed `proxenos-grants` binding vector, read as opaque bytes.
fn binding_bytes(file: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../proxenos-grants/tests/vectors")
        .join(file);
    std::fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn stem_file(name: &str) -> Vec<u8> {
    stem_file_in(&committed_vectors_dir(), name)
}

fn stem_file_in(dir: &std::path::Path, name: &str) -> Vec<u8> {
    let path = dir.join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn committed_root_pub() -> Vec<u8> {
    let path = committed_vectors_dir().join("root-pub.sec1");
    std::fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

// ---------------------------------------------------------------------------
// Handwritten protobuf WRITER (wire spec, not prost).
// ---------------------------------------------------------------------------

fn varint(mut value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    while value >= 0x80 {
        out.push((value as u8) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
    out
}

fn field_key(tag: u32, wire_type: u8) -> Vec<u8> {
    varint((u64::from(tag) << 3) | u64::from(wire_type))
}

fn field_varint(tag: u32, value: u64) -> Vec<u8> {
    let mut out = field_key(tag, 0);
    out.extend_from_slice(&varint(value));
    out
}

fn field_bytes(tag: u32, body: &[u8]) -> Vec<u8> {
    let mut out = field_key(tag, 2);
    out.extend_from_slice(&varint(body.len() as u64));
    out.extend_from_slice(body);
    out
}

fn field_str(tag: u32, s: &str) -> Vec<u8> {
    field_bytes(tag, s.as_bytes())
}

// ---------------------------------------------------------------------------
// Handwritten protobuf READER + the eight-rule canonical wire scan.
// ---------------------------------------------------------------------------

/// Which of the eight rules a hostile encoding violates. Production returns
/// one opaque `NonCanonicalWire`; rule attribution exists only here, so the
/// committed refusal stems can be asserted against the EXACT rule they exist
/// to pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Violation {
    /// Rule 1: a non-minimal varint — key, length prefix, or value.
    NonMinimalVarint,
    /// Rule 2: a varint on a KNOWN tag outside its declared type.
    VarintOutsideDeclaredType,
    /// Rule 3: a group wire type (3 or 4).
    GroupWireType,
    /// Rule 4: tags in decreasing order.
    DecreasingTag,
    /// Rule 5: a repeat of a known, non-repeated tag.
    RepeatedKnownTag,
    /// Rule 6: a known tag carrying the wrong wire type.
    WrongWireType,
    /// Rule 8: truncated/overrun frame, a varint longer than ten bytes, or a
    /// field key above the wire grammar's ceiling (a key varint above
    /// `u32::MAX` — a tag above 2^29 − 1, protobuf's own field-number bound).
    Frame,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FieldKind {
    VarintU32,
    VarintU64,
    VarintBool,
    Bytes,
}

/// `GrantRecordPayload`: tags 1–10 (manifest field table).
const RECORD_FIELDS: &[(u32, FieldKind)] = &[
    (1, FieldKind::VarintU32),   // format_version
    (2, FieldKind::Bytes),       // grant_id
    (3, FieldKind::Bytes),       // subject_user
    (4, FieldKind::Bytes),       // seat_device_uuid
    (5, FieldKind::VarintU32),   // class
    (6, FieldKind::Bytes),       // binding
    (7, FieldKind::VarintU64),   // not_before_unix
    (8, FieldKind::VarintU64),   // expires_at_unix
    (9, FieldKind::VarintU32),   // use_count
    (10, FieldKind::VarintBool), // human_in_loop
];

/// The `GrantRecord`/`GrantSet` wrapper framing: payload at tag 1, signature
/// at tag 2, in that order (enforced by rules 4 + 5).
const WRAPPER_FIELDS: &[(u32, FieldKind)] = &[(1, FieldKind::Bytes), (2, FieldKind::Bytes)];

/// `GrantSetPayload`: tags 1–7; tag 4 (`records`) is the grant plane's only
/// repeated field and the one nested descent.
const SET_FIELDS: &[(u32, FieldKind)] = &[
    (1, FieldKind::VarintU32), // format_version
    (2, FieldKind::VarintU64), // seq
    (3, FieldKind::Bytes),     // authority_key_sec1
    (4, FieldKind::Bytes),     // records (repeated; wrapper descent)
    (5, FieldKind::Bytes),     // scope_device_uuid
    (6, FieldKind::VarintU64), // issued_at_unix
    (7, FieldKind::VarintU64), // refresh_interval_secs
];
const SET_RECORDS_TAG: u32 = 4;

fn minimal_varint_len(value: u64) -> usize {
    let mut len = 1;
    let mut v = value;
    while v >= 0x80 {
        len += 1;
        v >>= 7;
    }
    len
}

/// Read one varint, enforcing rule 8 (no overrun, ≤ 10 bytes) and rule 1
/// (the consumed length equals the minimal length of the recovered value).
fn read_varint(bytes: &[u8], pos: &mut usize) -> Result<u64, Violation> {
    let mut value: u64 = 0;
    let mut shift = 0u32;
    let mut consumed = 0usize;
    loop {
        let byte = *bytes.get(*pos + consumed).ok_or(Violation::Frame)?;
        consumed += 1;
        if consumed > 10 {
            return Err(Violation::Frame);
        }
        // The tenth byte of a u64 varint may contribute only its low bit.
        if shift == 63 && (byte & 0x7E) != 0 {
            return Err(Violation::Frame);
        }
        value |= u64::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            break;
        }
        shift += 7;
    }
    if consumed != minimal_varint_len(value) {
        return Err(Violation::NonMinimalVarint);
    }
    *pos += consumed;
    Ok(value)
}

struct Field {
    tag: u32,
    wire_type: u8,
    /// For wire type 2: the body's span. For other types: the value span.
    body: std::ops::Range<usize>,
    /// For wire type 0: the decoded value.
    varint_value: u64,
}

/// Read one field (key + value), enforcing rules 1, 3, and 8. Rules 2/4/5/6
/// are the walker's, because they need the known-field table and tag history.
fn read_field(bytes: &[u8], pos: &mut usize) -> Result<Field, Violation> {
    let key = read_varint(bytes, pos)?;
    // Rule 8's key ceiling (the post-cut review's F1): a key varint above
    // `u32::MAX` — equivalently a tag above 2^29 − 1, protobuf's own
    // field-number ceiling — refuses. The production reader is structurally
    // bounded there, so accepting more here would make the two judges
    // disagree on signed bytes.
    if key > u64::from(u32::MAX) {
        return Err(Violation::Frame);
    }
    let tag = (key >> 3) as u32;
    if tag == 0 {
        return Err(Violation::Frame);
    }
    let wire_type = (key & 0x7) as u8;
    match wire_type {
        0 => {
            let start = *pos;
            let value = read_varint(bytes, pos)?;
            Ok(Field {
                tag,
                wire_type,
                body: start..*pos,
                varint_value: value,
            })
        }
        1 | 5 => {
            let len = if wire_type == 1 { 8 } else { 4 };
            let start = *pos;
            if bytes.len() - start < len {
                return Err(Violation::Frame);
            }
            *pos += len;
            Ok(Field {
                tag,
                wire_type,
                body: start..*pos,
                varint_value: 0,
            })
        }
        2 => {
            let len = read_varint(bytes, pos)?;
            let len = usize::try_from(len).map_err(|_| Violation::Frame)?;
            let start = *pos;
            if bytes.len() - start < len {
                return Err(Violation::Frame);
            }
            *pos += len;
            Ok(Field {
                tag,
                wire_type,
                body: start..*pos,
                varint_value: 0,
            })
        }
        3 | 4 => Err(Violation::GroupWireType),
        _ => Err(Violation::Frame),
    }
}

/// The flat scan: one message level against a known-field table. Applies all
/// eight rules; rule 7's exemptions (unknown tags may repeat, may carry any
/// of the four legal wire types, and are exempt from the declared-type rules)
/// are the `known == None` arms.
fn scan_flat(bytes: &[u8], known: &[(u32, FieldKind)]) -> Result<(), Violation> {
    let mut pos = 0usize;
    let mut previous_tag = 0u32;
    let mut seen_known: Vec<u32> = Vec::new();
    while pos < bytes.len() {
        let field = read_field(bytes, &mut pos)?;
        if field.tag < previous_tag {
            return Err(Violation::DecreasingTag);
        }
        previous_tag = field.tag;
        let known_kind = known
            .iter()
            .find(|(tag, _)| *tag == field.tag)
            .map(|(_, kind)| *kind);
        if let Some(kind) = known_kind {
            if seen_known.contains(&field.tag) {
                return Err(Violation::RepeatedKnownTag);
            }
            seen_known.push(field.tag);
            let expected_wire_type = match kind {
                FieldKind::Bytes => 2,
                _ => 0,
            };
            if field.wire_type != expected_wire_type {
                return Err(Violation::WrongWireType);
            }
            match kind {
                FieldKind::VarintU32 if field.varint_value > u64::from(u32::MAX) => {
                    return Err(Violation::VarintOutsideDeclaredType);
                }
                FieldKind::VarintBool if field.varint_value > 1 => {
                    return Err(Violation::VarintOutsideDeclaredType);
                }
                _ => {}
            }
        }
    }
    // Rule 8's trailing-bytes half: the loop consumed to exactly the end or a
    // read already refused.
    Ok(())
}

/// The set scan: the set's own bytes hard-error; tag 4 descends one level
/// into the wrapper framing, and a violation INSIDE a wrapper body names that
/// record for DROPPING instead (failure granularity is part of the contract).
fn scan_set(bytes: &[u8]) -> Result<Vec<usize>, Violation> {
    let mut pos = 0usize;
    let mut previous_tag = 0u32;
    let mut seen_known: Vec<u32> = Vec::new();
    let mut record_index = 0usize;
    let mut dropped: Vec<usize> = Vec::new();
    while pos < bytes.len() {
        let field = read_field(bytes, &mut pos)?;
        if field.tag < previous_tag {
            return Err(Violation::DecreasingTag);
        }
        previous_tag = field.tag;
        let known_kind = SET_FIELDS
            .iter()
            .find(|(tag, _)| *tag == field.tag)
            .map(|(_, kind)| *kind);
        if let Some(kind) = known_kind {
            if field.tag == SET_RECORDS_TAG {
                if field.wire_type != 2 {
                    return Err(Violation::WrongWireType);
                }
                if scan_flat(&bytes[field.body.clone()], WRAPPER_FIELDS).is_err() {
                    dropped.push(record_index);
                }
                record_index += 1;
                continue;
            }
            if seen_known.contains(&field.tag) {
                return Err(Violation::RepeatedKnownTag);
            }
            seen_known.push(field.tag);
            let expected_wire_type = match kind {
                FieldKind::Bytes => 2,
                _ => 0,
            };
            if field.wire_type != expected_wire_type {
                return Err(Violation::WrongWireType);
            }
            match kind {
                FieldKind::VarintU32 if field.varint_value > u64::from(u32::MAX) => {
                    return Err(Violation::VarintOutsideDeclaredType);
                }
                FieldKind::VarintBool if field.varint_value > 1 => {
                    return Err(Violation::VarintOutsideDeclaredType);
                }
                _ => {}
            }
        }
    }
    Ok(dropped)
}

/// Parse a full wrapper (`.bin`) with the handwritten reader: payload at tag
/// 1, signature at tag 2, nothing else demanded of unknown outer tags (the
/// outer envelope is unsigned and unscanned by contract — parsed here only to
/// check the file-shape claim that `.bin` carries the exact sibling files).
fn parse_wrapper(bytes: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let mut pos = 0usize;
    let mut payload: Option<Vec<u8>> = None;
    let mut sig: Option<Vec<u8>> = None;
    while pos < bytes.len() {
        let field = read_field(bytes, &mut pos).expect("wrapper field");
        match (field.tag, field.wire_type) {
            (1, 2) => payload = Some(bytes[field.body].to_vec()),
            (2, 2) => sig = Some(bytes[field.body].to_vec()),
            _ => {}
        }
    }
    (payload.expect("wrapper payload"), sig.expect("wrapper sig"))
}

// ---------------------------------------------------------------------------
// The derivation: every stem's payload, signature, and wrapper from manifest
// literals + the opaque binding inputs.
// ---------------------------------------------------------------------------

fn signing_key() -> SigningKey {
    SigningKey::from_slice(&VECTOR_SIGNING_SCALAR).unwrap()
}

fn sign(label: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut msg = label.to_vec();
    msg.extend_from_slice(payload);
    let sig: Signature = signing_key().sign(&msg);
    sig.to_bytes().to_vec()
}

fn wrapper(payload: &[u8], sig: &[u8]) -> Vec<u8> {
    let mut out = field_bytes(1, payload);
    out.extend_from_slice(&field_bytes(2, sig));
    out
}

struct DerivedStem {
    name: &'static str,
    payload: Vec<u8>,
    sig: Vec<u8>,
    full: Vec<u8>,
}

fn stem(name: &'static str, payload: Vec<u8>, sig: Vec<u8>) -> DerivedStem {
    let full = wrapper(&payload, &sig);
    DerivedStem {
        name,
        payload,
        sig,
        full,
    }
}

/// A record payload from the manifest's field table. `format_version_field`
/// is passed as raw bytes so the max-version stems can carry the exact
/// `08 FF FF FF FF 0F` and the live stems the canonical `08 01`.
#[allow(clippy::too_many_arguments)]
fn record_payload(
    format_version_field: &[u8],
    grant_id: &str,
    class: u64,
    binding: &[u8],
    use_count: Option<u64>,
    human_in_loop: bool,
) -> Vec<u8> {
    let mut out = format_version_field.to_vec();
    out.extend_from_slice(&field_str(2, grant_id));
    out.extend_from_slice(&field_str(3, SUBJECT_USER));
    out.extend_from_slice(&field_str(4, SEAT));
    out.extend_from_slice(&field_varint(5, class));
    out.extend_from_slice(&field_bytes(6, binding));
    out.extend_from_slice(&field_varint(7, NOT_BEFORE));
    out.extend_from_slice(&field_varint(8, EXPIRES_AT));
    if let Some(count) = use_count {
        out.extend_from_slice(&field_varint(9, count));
    }
    if human_in_loop {
        out.extend_from_slice(&field_varint(10, 1));
    }
    out
}

const CANONICAL_V1_FIELD1: [u8; 2] = [0x08, 0x01];

/// A set payload from the manifest's field table, over already-derived full
/// record bytes.
fn set_payload(format_version_field: &[u8], records: &[&[u8]]) -> Vec<u8> {
    let mut out = format_version_field.to_vec();
    out.extend_from_slice(&field_varint(2, SET_SEQ));
    out.extend_from_slice(&field_bytes(3, &committed_root_pub()));
    for record in records {
        out.extend_from_slice(&field_bytes(4, record));
    }
    out.extend_from_slice(&field_str(5, SEAT));
    out.extend_from_slice(&field_varint(6, SET_ISSUED_AT));
    out.extend_from_slice(&field_varint(7, SET_REFRESH_SECS));
    out
}

struct Derivation {
    live: Vec<DerivedStem>,
    frozen: Vec<DerivedStem>,
}

fn derive_all() -> Derivation {
    let admission_binding = binding_bytes("binding-ssh-admission.bin");
    let signing_binding = binding_bytes("binding-ssh-signing-wildcards.bin");
    let egress_binding = binding_bytes("binding-inference-egress-any.bin");

    // --- the four launch-v1 acceptance stems ---
    let admission = record_payload(
        &CANONICAL_V1_FIELD1,
        "vector-grant-ssh-admission",
        1,
        &admission_binding,
        None,
        false,
    );
    let signing = record_payload(
        &CANONICAL_V1_FIELD1,
        "vector-grant-ssh-signing",
        2,
        &signing_binding,
        None,
        true,
    );
    let egress = record_payload(
        &CANONICAL_V1_FIELD1,
        "vector-grant-inference-egress",
        3,
        &egress_binding,
        Some(7),
        false,
    );
    let admission_stem = stem(
        "grant-ssh-admission-v1",
        admission.clone(),
        sign(ADMISSION_LABEL, &admission),
    );
    let signing_stem = stem(
        "grant-ssh-signing-v1",
        signing.clone(),
        sign(SIGNING_LABEL, &signing),
    );
    let egress_stem = stem(
        "grant-inference-egress-v1",
        egress.clone(),
        sign(EGRESS_LABEL, &egress),
    );
    let set = set_payload(
        &CANONICAL_V1_FIELD1,
        &[&admission_stem.full, &signing_stem.full, &egress_stem.full],
    );
    let set_stem = stem("grant-set-v1", set.clone(), sign(SET_LABEL, &set));

    // --- the two unknown-field acceptance stems ---
    let mut admission_unknown = admission.clone();
    admission_unknown.extend_from_slice(&UNKNOWN_FIELD_SUFFIX);
    let admission_unknown_stem = stem(
        "grant-ssh-admission-v1-unknown-field",
        admission_unknown.clone(),
        sign(ADMISSION_LABEL, &admission_unknown),
    );
    let mut set_unknown = set_payload(
        &CANONICAL_V1_FIELD1,
        &[
            &admission_unknown_stem.full,
            &signing_stem.full,
            &egress_stem.full,
        ],
    );
    set_unknown.extend_from_slice(&UNKNOWN_FIELD_SUFFIX);
    let set_unknown_stem = stem(
        "grant-set-v1-unknown-field",
        set_unknown.clone(),
        sign(SET_LABEL, &set_unknown),
    );

    // --- the three frozen max-version stems (zero signatures by contract) ---
    let version_max_record = record_payload(
        &VERSION_MAX_FIELD1,
        "vector-grant-ssh-admission-version-max-refused",
        1,
        &admission_binding,
        None,
        false,
    );
    let version_max_record_stem = stem(
        "grant-ssh-admission-version-max-refused",
        version_max_record,
        vec![0u8; 64],
    );
    let version_max_set = set_payload(
        &VERSION_MAX_FIELD1,
        &[&admission_stem.full, &signing_stem.full, &egress_stem.full],
    );
    let version_max_set_stem = stem(
        "grant-set-version-max-refused",
        version_max_set,
        vec![0u8; 64],
    );
    let mixed_version_set = set_payload(
        &CANONICAL_V1_FIELD1,
        &[&admission_stem.full, &version_max_record_stem.full],
    );
    let mixed_version_stem = stem(
        "grant-set-v1-with-version-max-record",
        mixed_version_set.clone(),
        sign(SET_LABEL, &mixed_version_set),
    );

    // --- the three frozen canonical-encoding stems (valid signatures by
    // contract: the refusal must fire at the scan, after the signature) ---

    // Rule 1: the admission payload's field-1 value varint re-spelled
    // `08 81 00` — a pure one-mutation byte splice of the acceptance payload.
    assert_eq!(&admission[..2], &CANONICAL_V1_FIELD1);
    let mut nonminimal = vec![0x08, 0x81, 0x00];
    nonminimal.extend_from_slice(&admission[2..]);
    let nonminimal_stem = stem(
        "grant-ssh-admission-v1-nonminimal-varint-refused",
        nonminimal.clone(),
        sign(ADMISSION_LABEL, &nonminimal),
    );

    // Rule 4: the set payload with the whole tag-3 field emitted before the
    // whole tag-2 field (tag order 1, 3, 2, 4, 4, 4, 5, 6, 7).
    assert_eq!(&set[..2], &CANONICAL_V1_FIELD1);
    assert_eq!(set[2], 0x10, "tag-2 key where the splice expects it");
    assert_eq!(set[4], 0x1A, "tag-3 key where the splice expects it");
    assert_eq!(set[5], 0x41, "the 65-byte authority key length");
    let tag2 = &set[2..4];
    let tag3 = &set[4..71];
    let mut reordered = set[..2].to_vec();
    reordered.extend_from_slice(tag3);
    reordered.extend_from_slice(tag2);
    reordered.extend_from_slice(&set[71..]);
    assert_eq!(reordered.len(), set.len());
    let reordered_stem = stem(
        "grant-set-v1-reordered-fields-refused",
        reordered.clone(),
        sign(SET_LABEL, &reordered),
    );

    // Rule 5 at drop granularity: a valid v1 set carrying the clean admission
    // record plus a distinct-id mutant whose payload appends tag 10 twice.
    let mut duplicated_tag_payload = record_payload(
        &CANONICAL_V1_FIELD1,
        "vector-grant-ssh-admission-duplicated-tag",
        1,
        &admission_binding,
        None,
        false,
    );
    duplicated_tag_payload.extend_from_slice(&DUPLICATED_TAG_SUFFIX);
    let duplicated_tag_record = stem(
        "grant-ssh-admission-duplicated-tag (nested only)",
        duplicated_tag_payload.clone(),
        sign(ADMISSION_LABEL, &duplicated_tag_payload),
    );
    let duplicated_tag_set = set_payload(
        &CANONICAL_V1_FIELD1,
        &[&admission_stem.full, &duplicated_tag_record.full],
    );
    let duplicated_tag_stem = stem(
        "grant-set-v1-with-duplicated-tag-record",
        duplicated_tag_set.clone(),
        sign(SET_LABEL, &duplicated_tag_set),
    );

    // The decode-granularity stem (the Sol post-cut review's finding 1): a
    // valid v1 set whose MIDDLE record wrapper is well-framed at tag 4 but
    // truncated INSIDE (inner tag 1 claims five bytes, one present) — between
    // two valid records, so index bookkeeping is proven to resume across the
    // drop. An eager recursive container decode fails outright on these
    // bytes; a conforming verifier judges record bytes per-record and
    // installs the set with exactly that record dropped.
    let undecodable_set = set_payload(
        &CANONICAL_V1_FIELD1,
        &[
            &admission_stem.full,
            &UNDECODABLE_WRAPPER_BODY[..],
            &signing_stem.full,
        ],
    );
    let undecodable_stem = stem(
        "grant-set-v1-with-undecodable-record",
        undecodable_set.clone(),
        sign(SET_LABEL, &undecodable_set),
    );

    Derivation {
        live: vec![
            admission_stem,
            signing_stem,
            egress_stem,
            set_stem,
            admission_unknown_stem,
            set_unknown_stem,
        ],
        frozen: vec![
            version_max_record_stem,
            version_max_set_stem,
            mixed_version_stem,
            nonminimal_stem,
            reordered_stem,
            duplicated_tag_stem,
            undecodable_stem,
        ],
    }
}

fn all_stems(derived: &Derivation) -> Vec<&DerivedStem> {
    derived.live.iter().chain(derived.frozen.iter()).collect()
}

// ---------------------------------------------------------------------------
// The default gate.
// ---------------------------------------------------------------------------

/// The manifest's provenance requirement, executed: every committed
/// `*-payload.bin` and full `.bin` equals the handwritten derivation,
/// byte-for-byte, and every `-sig.bin` equals the independently reconstructed
/// RFC 6979 signature (or exactly 64 zero bytes for the two version-refusal
/// stems).
#[test]
fn the_derivation_matches_every_committed_stem_byte_for_byte() {
    derivation_matches_every_stem_in(&committed_vectors_dir());
}

fn derivation_matches_every_stem_in(dir: &std::path::Path) {
    let derived = derive_all();
    for stem in all_stems(&derived) {
        assert_eq!(
            stem.payload,
            stem_file_in(dir, &format!("{}-payload.bin", stem.name)),
            "{}-payload.bin differs from the manifest derivation",
            stem.name
        );
        assert_eq!(
            stem.sig,
            stem_file_in(dir, &format!("{}-sig.bin", stem.name)),
            "{}-sig.bin differs from the reconstructed signature",
            stem.name
        );
        assert_eq!(
            stem.full,
            stem_file_in(dir, &format!("{}.bin", stem.name)),
            "{}.bin differs from the derived wrapper",
            stem.name
        );
    }
}

/// The committed issuer key is the scalar's public half, each committed
/// `-sig.bin` is exactly the signature carried inside its full artifact, and
/// every valid signature verifies over the derived `label || payload`
/// preimage against the committed `root-pub.sec1`.
#[test]
fn every_signature_is_carried_verbatim_and_verifies_independently() {
    signatures_carried_and_verify_in(&committed_vectors_dir());
}

fn signatures_carried_and_verify_in(dir: &std::path::Path) {
    let root_pub = committed_root_pub();
    assert_eq!(
        root_pub,
        signing_key().verifying_key().to_sec1_bytes().to_vec(),
        "root-pub.sec1 is not the vector scalar's public half"
    );
    let verifier = VerifyingKey::from_sec1_bytes(&root_pub).unwrap();

    let derived = derive_all();
    let labels: &[(&str, Option<&[u8]>)] = &[
        ("grant-ssh-admission-v1", Some(ADMISSION_LABEL)),
        ("grant-ssh-signing-v1", Some(SIGNING_LABEL)),
        ("grant-inference-egress-v1", Some(EGRESS_LABEL)),
        ("grant-set-v1", Some(SET_LABEL)),
        (
            "grant-ssh-admission-v1-unknown-field",
            Some(ADMISSION_LABEL),
        ),
        ("grant-set-v1-unknown-field", Some(SET_LABEL)),
        ("grant-ssh-admission-version-max-refused", None),
        ("grant-set-version-max-refused", None),
        ("grant-set-v1-with-version-max-record", Some(SET_LABEL)),
        (
            "grant-ssh-admission-v1-nonminimal-varint-refused",
            Some(ADMISSION_LABEL),
        ),
        ("grant-set-v1-reordered-fields-refused", Some(SET_LABEL)),
        ("grant-set-v1-with-duplicated-tag-record", Some(SET_LABEL)),
        ("grant-set-v1-with-undecodable-record", Some(SET_LABEL)),
    ];
    assert_eq!(labels.len(), all_stems(&derived).len());
    for (name, label) in labels {
        let full = stem_file_in(dir, &format!("{name}.bin"));
        let payload = stem_file_in(dir, &format!("{name}-payload.bin"));
        let sig = stem_file_in(dir, &format!("{name}-sig.bin"));
        let (wrapped_payload, wrapped_sig) = parse_wrapper(&full);
        assert_eq!(
            wrapped_payload, payload,
            "{name}: .bin payload != -payload.bin"
        );
        assert_eq!(wrapped_sig, sig, "{name}: .bin signature != -sig.bin");
        match label {
            Some(label) => {
                let mut msg = label.to_vec();
                msg.extend_from_slice(&payload);
                let sig = Signature::from_slice(&sig).expect("64-byte r||s");
                verifier
                    .verify(&msg, &sig)
                    .unwrap_or_else(|_| panic!("{name}: signature does not verify"));
            }
            None => {
                assert_eq!(sig, vec![0u8; 64], "{name}: expected the zero signature");
            }
        }
    }
}

/// The scan half of conformance, acceptance direction: every acceptance
/// payload is scan-clean — INCLUDING the unknown-field pair (unknown tags are
/// accepted; a derivation that refuses unknown tags is non-conforming) and
/// BOTH max-version payloads (their canonical `u32::MAX` varint passes rules
/// 1 and 2, proving their refusal is purely the version gate's).
#[test]
fn the_scan_accepts_every_acceptance_and_version_payload() {
    let record_payloads = [
        "grant-ssh-admission-v1",
        "grant-ssh-signing-v1",
        "grant-inference-egress-v1",
        "grant-ssh-admission-v1-unknown-field",
        "grant-ssh-admission-version-max-refused",
    ];
    for name in record_payloads {
        assert_eq!(
            scan_flat(&stem_file(&format!("{name}-payload.bin")), RECORD_FIELDS),
            Ok(()),
            "{name}: record payload must be scan-clean"
        );
    }
    let set_payloads = [
        "grant-set-v1",
        "grant-set-v1-unknown-field",
        "grant-set-version-max-refused",
        "grant-set-v1-with-version-max-record",
    ];
    for name in set_payloads {
        assert_eq!(
            scan_set(&stem_file(&format!("{name}-payload.bin"))),
            Ok(vec![]),
            "{name}: set payload must be scan-clean with no dropped wrapper"
        );
    }
}

/// The scan half of conformance, refusal direction: each canonical-encoding
/// stem refuses (or drops) at the EXACT rule it exists to pin — attribution
/// the production scan's single opaque error cannot express.
#[test]
fn the_scan_refuses_each_canonical_stem_at_its_exact_rule() {
    assert_eq!(
        scan_flat(
            &stem_file("grant-ssh-admission-v1-nonminimal-varint-refused-payload.bin"),
            RECORD_FIELDS
        ),
        Err(Violation::NonMinimalVarint),
        "rule 1"
    );
    assert_eq!(
        scan_set(&stem_file(
            "grant-set-v1-reordered-fields-refused-payload.bin"
        )),
        Err(Violation::DecreasingTag),
        "rule 4 — the deliberate dialect"
    );
    // The duplicated-tag stem: the OUTER set bytes are clean (the fault is
    // inside a record payload, invisible to the one-level wrapper walk) and
    // the drop comes from the nested record's own payload scan — the
    // granularity the contract specifies.
    let mixed = stem_file("grant-set-v1-with-duplicated-tag-record-payload.bin");
    assert_eq!(scan_set(&mixed), Ok(vec![]), "outer set bytes are clean");
    let nested = nested_record_payloads(&mixed);
    assert_eq!(nested.len(), 2);
    assert_eq!(
        scan_flat(&nested[0], RECORD_FIELDS),
        Ok(()),
        "the clean admission record survives"
    );
    assert_eq!(
        scan_flat(&nested[1], RECORD_FIELDS),
        Err(Violation::RepeatedKnownTag),
        "rule 5 — the mutant drops"
    );
    // The decode-granularity stem: the outer container is clean, and the
    // one-level wrapper walk names exactly the MIDDLE record (index 1, the
    // truncated body) for dropping — indices resume correctly across it.
    let undecodable = stem_file("grant-set-v1-with-undecodable-record-payload.bin");
    assert_eq!(
        scan_set(&undecodable),
        Ok(vec![1]),
        "the truncated wrapper body names record 1 to drop; the set installs"
    );
}

/// The committed corpus is EXACTLY the manifest's stems — every expected file
/// present, no stragglers. Without this, an obsolete corpus (say, a
/// twelve-stem one after a thirteen-stem manifest) keeps passing by only
/// checking the files it knows about.
#[test]
fn the_committed_grant_corpus_is_exactly_the_manifest_stems() {
    let derived = derive_all();
    let expected = expected_stem_files(&derived);
    assert_eq!(expected.len(), 39, "thirteen stems, three files each");
    let mut actual: Vec<String> = std::fs::read_dir(committed_vectors_dir())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("grant-") && name.ends_with(".bin"))
        .collect();
    actual.sort();
    assert_eq!(
        actual, expected,
        "the committed grant-*.bin corpus and the manifest stems must be \
         exactly the same set"
    );
}

/// Every file the manifest's stems imply, sorted — the shared inventory for
/// the corpus check (committed dir) and the staging reconciliation.
fn expected_stem_files(derived: &Derivation) -> Vec<String> {
    let mut expected: Vec<String> = all_stems(derived)
        .iter()
        .flat_map(|stem| {
            [
                format!("{}-payload.bin", stem.name),
                format!("{}-sig.bin", stem.name),
                format!("{}.bin", stem.name),
            ]
        })
        .collect();
    expected.sort();
    expected
}

/// Extract each nested record wrapper's tag-1 payload from a set payload,
/// with the handwritten reader.
fn nested_record_payloads(set_payload: &[u8]) -> Vec<Vec<u8>> {
    let mut pos = 0usize;
    let mut out = Vec::new();
    while pos < set_payload.len() {
        let field = read_field(set_payload, &mut pos).expect("set field");
        if field.tag == SET_RECORDS_TAG && field.wire_type == 2 {
            let (payload, _sig) = parse_wrapper(&set_payload[field.body]);
            out.push(payload);
        }
    }
    out
}

/// Each of the eight rules fires in isolation on synthetic messages — and
/// each of rule 7's exemptions holds. The committed stems execute rules 1, 4,
/// and 5 from files; this arm pins the remaining rules and the exemption
/// boundaries so the scanner itself is known-complete.
#[test]
fn every_scan_rule_and_exemption_fires_on_synthetic_messages() {
    // Rule 1 — non-minimal KEY varint (key 0x08 re-spelled 0x88 0x00).
    assert_eq!(
        scan_flat(&[0x88, 0x00, 0x01], RECORD_FIELDS),
        Err(Violation::NonMinimalVarint)
    );
    // Rule 1 — non-minimal LENGTH prefix on a known bytes field.
    let mut nonminimal_len = vec![0x12, 0x81, 0x00];
    nonminimal_len.push(b'x');
    assert_eq!(
        scan_flat(&nonminimal_len, RECORD_FIELDS),
        Err(Violation::NonMinimalVarint)
    );
    // Rule 1 — a non-minimal varint VALUE on an UNKNOWN tag still refuses
    // (rule 7 exempts unknown tags from rules 2/5/6, never from 1).
    assert_eq!(
        scan_flat(&[0xC0, 0x3E, 0x81, 0x00], RECORD_FIELDS),
        Err(Violation::NonMinimalVarint)
    );
    // Rule 2 — u32 field above u32::MAX (tag 1, value 2^32).
    let mut too_big = vec![0x08];
    too_big.extend_from_slice(&varint(1u64 << 32));
    assert_eq!(
        scan_flat(&too_big, RECORD_FIELDS),
        Err(Violation::VarintOutsideDeclaredType)
    );
    // Rule 2 — bool outside {0, 1} (tag 10, value 2).
    assert_eq!(
        scan_flat(&[0x50, 0x02], RECORD_FIELDS),
        Err(Violation::VarintOutsideDeclaredType)
    );
    // Rule 3 — group wire types, known and unknown tags alike.
    assert_eq!(
        scan_flat(&[0x0B], RECORD_FIELDS),
        Err(Violation::GroupWireType)
    );
    assert_eq!(
        scan_flat(&[0xC3, 0x3E], RECORD_FIELDS),
        Err(Violation::GroupWireType)
    );
    // Rule 4 — decreasing order, including for unknown tags.
    let mut decreasing = field_varint(7, 1);
    decreasing.extend_from_slice(&field_varint(5, 1));
    assert_eq!(
        scan_flat(&decreasing, RECORD_FIELDS),
        Err(Violation::DecreasingTag)
    );
    let mut unknown_decreasing = field_varint(1001, 1);
    unknown_decreasing.extend_from_slice(&field_varint(1000, 1));
    assert_eq!(
        scan_flat(&unknown_decreasing, RECORD_FIELDS),
        Err(Violation::DecreasingTag)
    );
    // Rule 5 — a known, non-repeated tag repeated (equal values change
    // nothing: the SPELLING is ambiguous).
    let mut repeated = field_varint(7, 1);
    repeated.extend_from_slice(&field_varint(7, 1));
    assert_eq!(
        scan_flat(&repeated, RECORD_FIELDS),
        Err(Violation::RepeatedKnownTag)
    );
    // Rule 6 — a known tag with the wrong wire type (tag 2 as varint;
    // tag 7 as length-delimited).
    assert_eq!(
        scan_flat(&[0x10, 0x01], RECORD_FIELDS),
        Err(Violation::WrongWireType)
    );
    assert_eq!(
        scan_flat(&field_bytes(7, b"x"), RECORD_FIELDS),
        Err(Violation::WrongWireType)
    );
    // Rule 7 — the exemptions: an unknown tag may repeat, and may carry any
    // of the four legal wire types.
    let mut unknown_ok = field_varint(1000, 1);
    unknown_ok.extend_from_slice(&field_varint(1000, 300));
    unknown_ok.extend_from_slice(&field_bytes(1001, b"abc"));
    unknown_ok.extend_from_slice(&[0xD1, 0x3E]); // tag 1002, fixed64
    unknown_ok.extend_from_slice(&[0u8; 8]);
    unknown_ok.extend_from_slice(&[0xDD, 0x3E]); // tag 1003, fixed32
    unknown_ok.extend_from_slice(&[0u8; 4]);
    assert_eq!(scan_flat(&unknown_ok, RECORD_FIELDS), Ok(()));
    // Rule 8's key ceiling (the post-cut review's F1): the LAST legal field
    // number (2^29 − 1) is accepted as an unknown tag; one past it — a key
    // varint above u32::MAX — refuses, matching the production reader's
    // structural bound.
    let at_ceiling = field_varint((1 << 29) - 1, 1);
    assert_eq!(scan_flat(&at_ceiling, RECORD_FIELDS), Ok(()));
    let mut above_ceiling = varint(1u64 << 32); // the key for tag 2^29, wire 0
    above_ceiling.push(0x01);
    assert_eq!(
        scan_flat(&above_ceiling, RECORD_FIELDS),
        Err(Violation::Frame)
    );
    // Rule 8 — truncated value, length overrun, oversized varint.
    assert_eq!(scan_flat(&[0x08], RECORD_FIELDS), Err(Violation::Frame));
    assert_eq!(
        scan_flat(&[0x12, 0x05, b'x'], RECORD_FIELDS),
        Err(Violation::Frame)
    );
    assert_eq!(
        scan_flat(
            &[
                0x08, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF
            ],
            RECORD_FIELDS
        ),
        Err(Violation::Frame)
    );

    // Set-granularity twins: a fault in the set's own bytes hard-errors; the
    // same fault inside a wrapper body names the record for dropping.
    let mut set_own_fault = field_varint(1, 1);
    set_own_fault.extend_from_slice(&[0x10, 0x81, 0x00]); // seq, non-minimal value
    assert_eq!(scan_set(&set_own_fault), Err(Violation::NonMinimalVarint));
    let mut ambiguous_wrapper = field_bytes(1, b"p");
    ambiguous_wrapper.extend_from_slice(&field_bytes(1, b"q")); // payload twice
    let mut set_with_bad_wrapper = field_varint(1, 1);
    set_with_bad_wrapper.extend_from_slice(&field_bytes(4, &wrapper(b"p", b"s")));
    set_with_bad_wrapper.extend_from_slice(&field_bytes(4, &ambiguous_wrapper));
    assert_eq!(scan_set(&set_with_bad_wrapper), Ok(vec![1]));
}

/// The structural-isolation tripwire: this binary's own source imports
/// neither prost nor any project crate. Advisory (a determined edit could
/// dodge a string match) — the post-cut review verifies by reading — but it
/// turns the likeliest accident into a red test.
#[test]
fn the_reference_imports_neither_prost_nor_project_code() {
    let source = include_str!("grant_vector_reference.rs");
    for forbidden in [
        "use prost",
        "prost::",
        "proxenos_mesh_cert::",
        "use proxenos_",
    ] {
        assert_eq!(
            source.matches(forbidden).count(),
            1, // exactly this test's own string literal
            "the reference derivation must not mention `{forbidden}`"
        );
    }
}

// ---------------------------------------------------------------------------
// The one-shot frozen-stem writer.
// ---------------------------------------------------------------------------

/// Writes the seven frozen stems (three max-version + three
/// canonical-encoding + the decode-granularity stem) ONCE. All target paths
/// are checked first and the writer refuses if ANY exists — this arm serves
/// a FROM-SCRATCH cut (an empty target) and the out-of-repo staging half of
/// the re-cut ceremony only. Changing a frozen stem never deletes-and-
/// rewrites in place: stage everything, pass `reconcile_staged_candidates`,
/// then copy the affected stem's reconciled files from the stage (the
/// manifest's §regeneration ceremony). The ordinary regeneration path has
/// no code for these files at all.
#[test]
#[ignore = "writes the seven FROZEN grant stems — run once per cut; refuses if any target exists"]
fn write_frozen_grant_stems_once() {
    // The one place besides `reconcile_staged_candidates` that honours the
    // staging override; unset, it targets the committed directory (the real
    // cut), where refuse-if-exists makes it inert.
    let dir = match std::env::var_os("PROXENOS_GRANT_VECTOR_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => committed_vectors_dir(),
    };
    std::fs::create_dir_all(&dir).unwrap();
    let derived = derive_all();
    let existing: Vec<String> = derived
        .frozen
        .iter()
        .flat_map(|stem| {
            [
                format!("{}-payload.bin", stem.name),
                format!("{}-sig.bin", stem.name),
                format!("{}.bin", stem.name),
            ]
        })
        .filter(|name| dir.join(name).exists())
        .collect();
    assert!(
        existing.is_empty(),
        "refusing to overwrite frozen stems: {existing:?} already exist(s) — \
         this writer serves a from-scratch cut or an out-of-repo stage; a \
         frozen-stem change promotes by COPYING the affected stem's \
         reconciled files from the stage (the manifest's re-cut ceremony), \
         never by deleting and rewriting in place"
    );
    for stem in &derived.frozen {
        std::fs::write(
            dir.join(format!("{}-payload.bin", stem.name)),
            &stem.payload,
        )
        .unwrap();
        std::fs::write(dir.join(format!("{}-sig.bin", stem.name)), &stem.sig).unwrap();
        std::fs::write(dir.join(format!("{}.bin", stem.name)), &stem.full).unwrap();
    }
}

/// The staging-reconciliation entry point (the pre-cut/re-cut gate): validate
/// candidates in `$PROXENOS_GRANT_VECTOR_DIR` — production-written live stems
/// plus reference-written frozen stems — against the handwritten derivation,
/// byte-for-byte with independent signature reconstruction. `#[ignore]`d and
/// env-REQUIRED, deliberately: the default tests above always judge the
/// committed contract and cannot be redirected, so a leaked environment
/// variable can never make the default gate green against non-repo bytes.
#[test]
#[ignore = "staging reconciliation — validates $PROXENOS_GRANT_VECTOR_DIR candidates; the default tests always judge the committed contract"]
fn reconcile_staged_candidates() {
    let dir = staged_dir();
    // Refuse the committed directory outright: reconciling it against
    // itself would be a tautology dressed as validation.
    let staged = std::fs::canonicalize(&dir)
        .unwrap_or_else(|e| panic!("canonicalize {}: {e}", dir.display()));
    let committed = std::fs::canonicalize(committed_vectors_dir()).expect("committed dir");
    assert_ne!(
        staged, committed,
        "PROXENOS_GRANT_VECTOR_DIR points at the committed vectors — stage \
         candidates in an out-of-repo directory instead"
    );
    // The staging directory must contain EXACTLY the manifest's files: a
    // stray file means the stage is polluted (wrong dir, leftover cut), and
    // a missing one means a writer did not run — either way the
    // reconciliation would be judging the wrong corpus.
    let derived = derive_all();
    let expected = expected_stem_files(&derived);
    let mut actual: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display()))
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    actual.sort();
    assert_eq!(
        actual, expected,
        "the staging directory must hold exactly the manifest's stem files \
         (run BOTH stagers into a fresh directory: regenerate_grant_vectors \
         and write_frozen_grant_stems_once)"
    );
    derivation_matches_every_stem_in(&dir);
    signatures_carried_and_verify_in(&dir);
}
