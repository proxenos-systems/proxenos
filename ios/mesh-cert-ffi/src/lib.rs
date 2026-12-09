// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The byzantion/1.5 C-ABI shim over `proxenos-mesh-cert`'s external-signer
//! mint API — **marshaling only**: every stamp, guard, and verification
//! lives in the gate-covered crate; this layer converts C buffers to crate
//! calls and back for the platform enclave layers (Swift/SE now, Kotlin
//! later).
//!
//! Since byzantion/5.2 the ABI speaks the crate's **signing-bytes** surface
//! (mesh-cert format v2, ADR 0019): the builders return the LABELED message
//! (`LABEL || payload_bytes`) the platform signs opaquely, the assemblers
//! validate + strip the known label, and the snapshot builder carries the
//! authorized-relay set (three parallel string columns; the crate validates
//! and force-stamps roles). The v1 symbols are DELETED — shim and app
//! version together; a stale caller fails at link, loudly.
//!
//! Custody is closed **structurally** at the ABI: one entry point per
//! custody class ([`pxm_external_cert_signing_bytes_se`]), never a numeric
//! custody parameter — the C mirror of the crate's closed
//! [`ExternalKeyCustody`] enum. A future custody class (StrongBox with the
//! Android app; TPM-/server-enclave-class per ADR 0016's append-only token
//! growth) is a NEW entry point over a NEW crate variant.
//!
//! Since gortyn/1.1 Chunk E the ABI also carries the GRANT surface (ADR
//! 0029 decision 5's rail): one record-builder entry point per class (the
//! closed-per-variant custody precedent — the C signatures differ
//! structurally anyway), the set builder, and their assemblers. The same
//! discipline exactly: every binding field crosses STRUCTURED (scalars +
//! parallel string columns; never opaque bytes), `proxenos-grants`'
//! `encode_binding` validates and canonicalizes inside the call, and
//! `grant_record_signing_bytes` / `grant_set_signing_bytes` force-stamp and
//! label — the prost binding bytes first exist INSIDE the returned signing
//! bytes, produced by the gate-covered crates from exactly the fields the
//! approval screen rendered. The set builder has **no scope parameter**:
//! one set per fleet is the composed default (ratified at the Chunk D spike
//! close), so a scoped set is structurally inexpressible here — a future
//! scoped builder is a NEW entry point at the recorded at-rest-exposure
//! trigger.
//!
//! The hand-authored header (`include/proxenos_mesh_cert_ffi.h`) is the ABI
//! contract; keep both in lockstep.
#![deny(missing_docs)]

use prost::Message;
use proxenos_grants::{
    Binding, InferenceEgressBindingV1, ProviderScopeV1, SshAdmissionBindingV1, SshSigningBindingV1,
    encode_binding,
};
use proxenos_mesh_cert::{
    CertError, CertPayload, DeviceCert, ExternalKeyCustody, GRANT_FORMAT_VERSION_V1,
    GRANT_INFERENCE_EGRESS_PROFILE_V1, GRANT_SET_PROFILE_V1, GRANT_SSH_ADMISSION_PROFILE_V1,
    GRANT_SSH_SIGNING_PROFILE_V1, GrantError, GrantProfile, GrantRecord, GrantRecordPayload,
    RelayEntry, assemble_cert_from_signing_bytes, assemble_grant_record, assemble_grant_set,
    assemble_snapshot_from_signing_bytes, external_cert_signing_bytes,
    external_snapshot_signing_bytes, grant_record_signing_bytes, grant_set_signing_bytes,
    relay_set_input_errors, resolve_grant_profile,
};

/// Success.
pub const PXM_OK: i32 = 0;
/// A required pointer was NULL, or a string argument was not valid UTF-8.
pub const PXM_ERR_INVALID_ARGUMENT: i32 = 1;
/// The issuer/authority key bytes do not parse as SEC1 P-256 (the crate's
/// fail-fast `BadRootKey`).
pub const PXM_ERR_BAD_ROOT_KEY: i32 = 2;
/// `capability_pubkey` equals `endpoint_id` — the forbidden key-slot
/// unification, refused at the source exactly as `mint` refuses it.
pub const PXM_ERR_UNIFIED_KEY_SLOTS: i32 = 3;
/// A cert buffer did not decode as an encoded `DeviceCert`.
pub const PXM_ERR_BAD_CERT_BYTES: i32 = 4;
/// An error the marshaling layer did not expect from the crate — a shim bug
/// (or a crate API change the shim missed), never a caller error.
pub const PXM_ERR_INTERNAL: i32 = 5;
/// A relay entry failed the crate's mint-time validation (the relay set
/// rule, `relay_set_input_errors`). byzantion/5.2.
pub const PXM_ERR_INVALID_RELAY_ENTRY: i32 = 6;
/// Signing bytes handed to an assembler do not start with the expected
/// domain label — a stale or cross-typed signer output. byzantion/5.2.
pub const PXM_ERR_SIGNING_BYTES_LABEL: i32 = 7;
/// `device_uuid` is not the canonical device-UUID form (36 bytes, lowercase
/// hex, 8-4-4-4-12) — the format-v3 grammar, refused at the mint site
/// exactly as `mint` refuses it (ADR 0030). gortyn/1.1. Unreachable from an
/// imported request (the app's decode pre-validates), like
/// [`PXM_ERR_UNIFIED_KEY_SLOTS`].
pub const PXM_ERR_NON_CANONICAL_DEVICE_UUID: i32 = 8;
/// `capability_pubkey` is not a 32-byte canonical Ed25519 encoding of a point
/// of exactly prime order — refused at the mint site exactly as the crate's
/// `mint` refuses it, alongside [`PXM_ERR_UNIFIED_KEY_SLOTS`].
///
/// This is the one refusal the approval surface cannot show the operator: a
/// low-order or mixed-order slot renders as ordinary confirmation words, so a
/// composer supplying one would otherwise be signed for.
pub const PXM_ERR_WEAK_CAPABILITY_KEY: i32 = 9;

// --- the grant surface's codes (gortyn/1.1 Chunk E; append-only) ----------

/// A grant-record buffer did not decode as an encoded `GrantRecord` (the
/// [`PXM_ERR_BAD_CERT_BYTES`] shape, for the set builder's record column).
pub const PXM_ERR_BAD_GRANT_RECORD_BYTES: i32 = 10;
/// The structured binding fields refuse under the production codec
/// (`proxenos_grants::encode_binding`): a malformed or empty required
/// dimension, an over-ceiling set, a bad fingerprint grammar, an unknown
/// vocabulary value, or an ambiguous wildcard/set pair. Unreachable from an
/// imported v5 request — the phone's decode refuses each of these BY NAME
/// (`malformedBinding`, `unsortedBindingSet`, `ambiguousWildcard`,
/// `badFingerprint`, …) before anything reaches this ABI.
pub const PXM_ERR_INVALID_BINDING: i32 = 11;
/// `use_count` is present and zero — a grant that authorizes nothing.
/// Unreachable from an imported request (`zeroGrantUseCount` refuses first).
pub const PXM_ERR_ZERO_USE_COUNT: i32 = 12;
/// The validity window is empty, inverted, or exceeds the format's hard
/// maximum. Unreachable from an imported request (`badGrantWindow`).
pub const PXM_ERR_VALIDITY_WINDOW_EXCEEDS_MAX: i32 = 13;
/// `refresh_interval_secs` is present and zero — every set stale at birth.
/// Unreachable from an imported request (the phone refuses a zero cadence).
pub const PXM_ERR_ZERO_REFRESH_INTERVAL: i32 = 14;
/// The set `seq` exceeds the JSON-safe wire ceiling. Transport hardening
/// only — the anti-brick control is the SIGNER'S stateful
/// `last_signed_seq + 1`, which no ABI parameter can override; a zero seq
/// surfaces as [`PXM_ERR_MALFORMED_GRANT`] (the crate's `Malformed`).
pub const PXM_ERR_SEQ_OUT_OF_RANGE: i32 = 15;
/// The record payload refuses the format's shape rules: a non-canonical
/// `grant_id` or UUID, an oversized binding, an empty window, a zero seq.
/// Unreachable from an imported request (`badGrantID` and friends).
pub const PXM_ERR_MALFORMED_GRANT: i32 = 16;
/// The class/version pair is not an accepted, mint-current grant profile —
/// collapses the crate's `UnsupportedVersion` / `UnknownClass` /
/// `UnsupportedProfile` / `ProfileMismatch` / `ProfileNotMintCurrent`, which
/// at this ABI all mean one thing: the class argument names nothing this
/// shim may mint or assemble (`privileged-command` lands here too — no
/// codec, so no builder entry point exists for it).
pub const PXM_ERR_UNSUPPORTED_GRANT_PROFILE: i32 = 17;
/// The set carries more records than the format ceiling.
pub const PXM_ERR_TOO_MANY_GRANT_RECORDS: i32 = 18;
/// Two records in one set share a `grant_id`. Unreachable from an imported
/// request (`duplicateGrantID` refuses the whole import first).
pub const PXM_ERR_DUPLICATE_GRANT_ID: i32 = 19;

fn code_for(err: CertError) -> i32 {
    match err {
        CertError::BadRootKey => PXM_ERR_BAD_ROOT_KEY,
        CertError::UnifiedKeySlots => PXM_ERR_UNIFIED_KEY_SLOTS,
        CertError::InvalidRelayEntry(_) => PXM_ERR_INVALID_RELAY_ENTRY,
        CertError::SigningBytesLabelMismatch => PXM_ERR_SIGNING_BYTES_LABEL,
        CertError::NonCanonicalDeviceUuid => PXM_ERR_NON_CANONICAL_DEVICE_UUID,
        CertError::WeakCapabilityKey => PXM_ERR_WEAK_CAPABILITY_KEY,
        // The builders/assemblers can only return the variants above today;
        // anything else means the crate grew a failure mode the shim does
        // not map yet — surface loudly as a shim bug, not a caller error.
        _ => PXM_ERR_INTERNAL,
    }
}

fn grant_code_for(err: GrantError) -> i32 {
    match err {
        // The authority-key parse failure is the cert surface's BadRootKey,
        // byte for byte — one code for one semantic.
        GrantError::BadAuthorityKey => PXM_ERR_BAD_ROOT_KEY,
        // Same reuse: a wrong/stale label at an assembler is the one
        // established label-mismatch code.
        GrantError::SigningBytesLabelMismatch => PXM_ERR_SIGNING_BYTES_LABEL,
        GrantError::ZeroUseCount => PXM_ERR_ZERO_USE_COUNT,
        GrantError::ValidityWindowExceedsMax => PXM_ERR_VALIDITY_WINDOW_EXCEEDS_MAX,
        GrantError::ZeroRefreshInterval => PXM_ERR_ZERO_REFRESH_INTERVAL,
        GrantError::SeqExceedsMax => PXM_ERR_SEQ_OUT_OF_RANGE,
        GrantError::Malformed => PXM_ERR_MALFORMED_GRANT,
        GrantError::TooManyRecords => PXM_ERR_TOO_MANY_GRANT_RECORDS,
        GrantError::DuplicateGrantId => PXM_ERR_DUPLICATE_GRANT_ID,
        GrantError::UnsupportedVersion
        | GrantError::UnknownClass
        | GrantError::UnsupportedProfile
        | GrantError::ProfileMismatch
        | GrantError::ProfileNotMintCurrent => PXM_ERR_UNSUPPORTED_GRANT_PROFILE,
        // Verify-side variants (AuthorityMismatch, ScopeMismatch, the
        // signature pair, NonCanonicalWire) cannot surface from the builder
        // and assembler seams this shim exposes — a shim bug if one does.
        _ => PXM_ERR_INTERNAL,
    }
}

/// Borrow a caller buffer. `len == 0` is a valid empty slice regardless of
/// `ptr` (NULL permitted).
///
/// # Safety
///
/// When `len > 0`, `ptr` must be non-NULL and valid for `len` bytes for the
/// duration of the call (the header's buffer contract).
unsafe fn arg_slice<'a>(ptr: *const u8, len: usize) -> Result<&'a [u8], i32> {
    if len == 0 {
        return Ok(&[]);
    }
    if ptr.is_null() {
        return Err(PXM_ERR_INVALID_ARGUMENT);
    }
    // SAFETY: non-NULL and valid for `len` bytes per this function's
    // contract (forwarded from the extern entry point's caller contract).
    Ok(unsafe { std::slice::from_raw_parts(ptr, len) })
}

/// Borrow a caller string buffer (UTF-8, no NUL terminator) as an owned
/// `String`.
///
/// # Safety
///
/// Same buffer contract as [`arg_slice`].
unsafe fn arg_string(ptr: *const u8, len: usize) -> Result<String, i32> {
    // SAFETY: forwarded caller contract (see arg_slice).
    let bytes = unsafe { arg_slice(ptr, len) }?;
    std::str::from_utf8(bytes)
        .map(str::to_owned)
        .map_err(|_| PXM_ERR_INVALID_ARGUMENT)
}

/// Read one parallel string column (`count` UTF-8 buffers). NULL arrays are
/// permitted only when `count == 0`.
///
/// # Safety
///
/// `ptrs`/`lens` must be valid for `count` elements; each `(ptrs[i],
/// lens[i])` must satisfy the [`arg_slice`] buffer contract.
unsafe fn arg_string_column(
    ptrs: *const *const u8,
    lens: *const usize,
    count: usize,
) -> Result<Vec<String>, i32> {
    if count == 0 {
        return Ok(Vec::new());
    }
    if ptrs.is_null() || lens.is_null() {
        return Err(PXM_ERR_INVALID_ARGUMENT);
    }
    // SAFETY: the two arrays are valid for `count` elements per this
    // function's contract; each element access forwards it to arg_string.
    unsafe {
        let ptrs = std::slice::from_raw_parts(ptrs, count);
        let lens = std::slice::from_raw_parts(lens, count);
        ptrs.iter()
            .zip(lens)
            .map(|(&ptr, &len)| arg_string(ptr, len))
            .collect()
    }
}

/// Hand a `Vec` to the caller as a `(ptr, len)` pair owned by the shim
/// allocator; the caller MUST release it via [`pxm_buf_free`] exactly once.
///
/// # Safety
///
/// `out_ptr` and `out_len` must be valid for writes.
unsafe fn write_out(bytes: Vec<u8>, out_ptr: *mut *mut u8, out_len: *mut usize) -> i32 {
    if out_ptr.is_null() || out_len.is_null() {
        return PXM_ERR_INVALID_ARGUMENT;
    }
    let boxed = bytes.into_boxed_slice();
    let len = boxed.len();
    let ptr = Box::into_raw(boxed).cast::<u8>();
    // SAFETY: valid for writes per this function's contract.
    unsafe {
        *out_ptr = ptr;
        *out_len = len;
    }
    PXM_OK
}

/// # Safety
///
/// Same contract as [`pxm_external_cert_signing_bytes_se`].
#[allow(clippy::too_many_arguments)] // the C ABI mirrors CertPayload's field list
unsafe fn cert_signing_bytes_impl(
    custody: ExternalKeyCustody,
    endpoint_id: *const u8,
    endpoint_id_len: usize,
    device_uuid_utf8: *const u8,
    device_uuid_len: usize,
    user_id_utf8: *const u8,
    user_id_len: usize,
    role_utf8: *const u8,
    role_len: usize,
    chain_depth: u32,
    not_before_unix: u64,
    not_after_unix: u64,
    capability_pubkey: *const u8,
    capability_pubkey_len: usize,
    issuer_pub_sec1: *const u8,
    issuer_pub_sec1_len: usize,
) -> Result<Vec<u8>, i32> {
    // SAFETY: every arg_* call forwards this function's caller contract.
    unsafe {
        let payload = CertPayload {
            endpoint_id: arg_slice(endpoint_id, endpoint_id_len)?.to_vec(),
            device_uuid: arg_string(device_uuid_utf8, device_uuid_len)?,
            user_id: arg_string(user_id_utf8, user_id_len)?,
            role: arg_string(role_utf8, role_len)?,
            chain_depth,
            // No route-carrying provision flow exists; the field joins the
            // ABI when one does (it stays empty in every flow).
            allowed_routes: vec![],
            not_after_unix,
            format_version: 0, // stamped by the crate
            capability_pubkey: arg_slice(capability_pubkey, capability_pubkey_len)?.to_vec(),
            transport_key_kind: 0, // stamped by the crate
            not_before_unix,
            key_provenance: 0,       // stamped by the crate (from `custody`)
            issuer_key_sec1: vec![], // stamped by the crate
        };
        let issuer = arg_slice(issuer_pub_sec1, issuer_pub_sec1_len)?;
        external_cert_signing_bytes(payload, custody, issuer).map_err(code_for)
    }
}

/// Build the canonical, ready-to-sign DeviceCert SIGNING BYTES with
/// **Secure-Enclave** custody (`proxenos-mesh-cert`'s
/// `external_cert_signing_bytes` under `ExternalKeyCustody::SecureEnclave`).
/// The crate — not the caller — stamps `format_version`,
/// `transport_key_kind`, `key_provenance` (`se`), and `issuer_key_sec1`,
/// refuses the forbidden key-slot unification, and prefixes the per-type
/// domain label. The out-buffer is the EXACT message to sign (P-256/ECDSA
/// over SHA-256, 64-byte `r||s`); reattach the signature with
/// [`pxm_assemble_cert_from_signing_bytes`].
///
/// # Safety
///
/// Every `(ptr, len)` input must satisfy the header's buffer contract
/// (valid for `len` bytes; `len == 0` permits NULL); string buffers are
/// UTF-8 without a NUL terminator; `out_ptr`/`out_len` must be valid for
/// writes. On `PXM_OK` the out-buffer is shim-owned — release it with
/// [`pxm_buf_free`] exactly once.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)] // the C ABI mirrors CertPayload's field list
pub unsafe extern "C" fn pxm_external_cert_signing_bytes_se(
    endpoint_id: *const u8,
    endpoint_id_len: usize,
    device_uuid_utf8: *const u8,
    device_uuid_len: usize,
    user_id_utf8: *const u8,
    user_id_len: usize,
    role_utf8: *const u8,
    role_len: usize,
    chain_depth: u32,
    not_before_unix: u64,
    not_after_unix: u64,
    capability_pubkey: *const u8,
    capability_pubkey_len: usize,
    issuer_pub_sec1: *const u8,
    issuer_pub_sec1_len: usize,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    // SAFETY: the entire caller contract is forwarded verbatim.
    unsafe {
        match cert_signing_bytes_impl(
            ExternalKeyCustody::SecureEnclave,
            endpoint_id,
            endpoint_id_len,
            device_uuid_utf8,
            device_uuid_len,
            user_id_utf8,
            user_id_len,
            role_utf8,
            role_len,
            chain_depth,
            not_before_unix,
            not_after_unix,
            capability_pubkey,
            capability_pubkey_len,
            issuer_pub_sec1,
            issuer_pub_sec1_len,
        ) {
            Ok(bytes) => write_out(bytes, out_ptr, out_len),
            Err(code) => code,
        }
    }
}

/// # Safety
///
/// Same contract as [`pxm_external_snapshot_signing_bytes`].
#[allow(clippy::too_many_arguments)] // the C ABI mirrors the builder's inputs
unsafe fn snapshot_signing_bytes_impl(
    epoch: u64,
    cert_ptrs: *const *const u8,
    cert_lens: *const usize,
    cert_count: usize,
    relay_name_ptrs: *const *const u8,
    relay_name_lens: *const usize,
    relay_url_ptrs: *const *const u8,
    relay_url_lens: *const usize,
    relay_region_ptrs: *const *const u8,
    relay_region_lens: *const usize,
    relay_count: usize,
    authority_pub_sec1: *const u8,
    authority_pub_sec1_len: usize,
) -> Result<Vec<u8>, i32> {
    // SAFETY: every raw access below forwards this function's caller
    // contract (each array valid for its declared element count; each
    // buffer valid per the header's buffer contract).
    unsafe {
        let mut certs = Vec::with_capacity(cert_count);
        if cert_count > 0 {
            if cert_ptrs.is_null() || cert_lens.is_null() {
                return Err(PXM_ERR_INVALID_ARGUMENT);
            }
            let ptrs = std::slice::from_raw_parts(cert_ptrs, cert_count);
            let lens = std::slice::from_raw_parts(cert_lens, cert_count);
            for (&ptr, &len) in ptrs.iter().zip(lens) {
                let bytes = arg_slice(ptr, len)?;
                certs.push(DeviceCert::decode(bytes).map_err(|_| PXM_ERR_BAD_CERT_BYTES)?);
            }
        }
        // The relay set as three parallel string columns (byzantion/5.2).
        // Marshaling only: the crate stamps the roles and applies the relay
        // set rule; an empty region string = unspecified.
        let names = arg_string_column(relay_name_ptrs, relay_name_lens, relay_count)?;
        let urls = arg_string_column(relay_url_ptrs, relay_url_lens, relay_count)?;
        let regions = arg_string_column(relay_region_ptrs, relay_region_lens, relay_count)?;
        let relays: Vec<RelayEntry> = names
            .into_iter()
            .zip(urls)
            .zip(regions)
            .map(|((name, url), region)| RelayEntry {
                name,
                url,
                roles: 0, // stamped by the crate
                region,
            })
            .collect();
        let authority = arg_slice(authority_pub_sec1, authority_pub_sec1_len)?;
        // Revocation is deliberately absent from the ABI: an externally-
        // signed revocation list has no producer (the crate API's recorded
        // trigger — the first phone-driven revocation ceremony).
        external_snapshot_signing_bytes(epoch, &certs, None, &relays, authority).map_err(code_for)
    }
}

/// Build the canonical, ready-to-sign membership-snapshot SIGNING BYTES
/// (`proxenos-mesh-cert`'s `external_snapshot_signing_bytes`): epoch + the
/// given ENCODED DeviceCerts + the authorized-relay set, no revocation. The
/// crate stamps the snapshot format version and the authority claim
/// (`authority_pub_sec1`, the external signer's own public key), validates
/// every relay entry (refusing malformed input —
/// [`PXM_ERR_INVALID_RELAY_ENTRY`]), force-stamps the relay role bit, and
/// prefixes the domain label. The out-buffer is the exact message to sign;
/// reattach with [`pxm_assemble_snapshot_from_signing_bytes`].
///
/// # Safety
///
/// `cert_ptrs`/`cert_lens` must be valid for `cert_count` elements (NULL
/// permitted when `cert_count == 0`), each element a buffer per the header
/// contract holding one encoded DeviceCert; the three relay string columns
/// (`relay_name_*`, `relay_url_*`, `relay_region_*`) must each be valid for
/// `relay_count` elements (NULL permitted when `relay_count == 0`), each
/// element a UTF-8 buffer; the remaining pointers as in
/// [`pxm_external_cert_signing_bytes_se`].
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)] // the C ABI mirrors the builder's inputs
pub unsafe extern "C" fn pxm_external_snapshot_signing_bytes(
    epoch: u64,
    cert_ptrs: *const *const u8,
    cert_lens: *const usize,
    cert_count: usize,
    relay_name_ptrs: *const *const u8,
    relay_name_lens: *const usize,
    relay_url_ptrs: *const *const u8,
    relay_url_lens: *const usize,
    relay_region_ptrs: *const *const u8,
    relay_region_lens: *const usize,
    relay_count: usize,
    authority_pub_sec1: *const u8,
    authority_pub_sec1_len: usize,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    // SAFETY: the entire caller contract is forwarded verbatim.
    unsafe {
        match snapshot_signing_bytes_impl(
            epoch,
            cert_ptrs,
            cert_lens,
            cert_count,
            relay_name_ptrs,
            relay_name_lens,
            relay_url_ptrs,
            relay_url_lens,
            relay_region_ptrs,
            relay_region_lens,
            relay_count,
            authority_pub_sec1,
            authority_pub_sec1_len,
        ) {
            Ok(bytes) => write_out(bytes, out_ptr, out_len),
            Err(code) => code,
        }
    }
}

/// Assemble an ENCODED DeviceCert from the exact signing bytes
/// ([`pxm_external_cert_signing_bytes_se`]) and the platform's 64-byte
/// `r||s` signature over them. The crate validates + strips the known
/// domain label ([`PXM_ERR_SIGNING_BYTES_LABEL`] on a stale or cross-typed
/// signer output) and stores the bare payload — marshaling validation, not
/// trust: `verify_cert` (crate-side, on the consuming machine) is the one
/// validator.
///
/// # Safety
///
/// Buffer and out-parameter contract as in
/// [`pxm_external_cert_signing_bytes_se`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pxm_assemble_cert_from_signing_bytes(
    signing_bytes: *const u8,
    signing_bytes_len: usize,
    sig64: *const u8,
    sig64_len: usize,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    // SAFETY: forwarded caller contract on every buffer.
    unsafe {
        let signing = match arg_slice(signing_bytes, signing_bytes_len) {
            Ok(bytes) => bytes.to_vec(),
            Err(code) => return code,
        };
        let sig = match arg_slice(sig64, sig64_len) {
            Ok(bytes) => bytes.to_vec(),
            Err(code) => return code,
        };
        match assemble_cert_from_signing_bytes(signing, sig) {
            Ok(cert) => write_out(cert.encode_to_vec(), out_ptr, out_len),
            Err(err) => code_for(err),
        }
    }
}

/// Assemble an ENCODED SignedSnapshot from the exact signing bytes
/// ([`pxm_external_snapshot_signing_bytes`]) and the platform's 64-byte
/// `r||s` signature over them. Validates + strips the snapshot domain
/// label, like [`pxm_assemble_cert_from_signing_bytes`] —
/// `AuthorizedSet::from_snapshot` is the validator.
///
/// # Safety
///
/// Buffer and out-parameter contract as in
/// [`pxm_external_cert_signing_bytes_se`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pxm_assemble_snapshot_from_signing_bytes(
    signing_bytes: *const u8,
    signing_bytes_len: usize,
    sig64: *const u8,
    sig64_len: usize,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    // SAFETY: forwarded caller contract on every buffer.
    unsafe {
        let signing = match arg_slice(signing_bytes, signing_bytes_len) {
            Ok(bytes) => bytes.to_vec(),
            Err(code) => return code,
        };
        let sig = match arg_slice(sig64, sig64_len) {
            Ok(bytes) => bytes.to_vec(),
            Err(code) => return code,
        };
        match assemble_snapshot_from_signing_bytes(signing, sig) {
            Ok(snapshot) => write_out(snapshot.encode_to_vec(), out_ptr, out_len),
            Err(err) => code_for(err),
        }
    }
}

/// Release a `pxm_*` out-buffer back to the shim allocator. NULL is a no-op.
///
/// # Safety
///
/// `(ptr, len)` must be exactly a pair produced by a `pxm_*` out-parameter,
/// released at most once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pxm_buf_free(ptr: *mut u8, len: usize) {
    if ptr.is_null() {
        return;
    }
    // SAFETY: (ptr, len) is an unreleased pxm_* out-buffer per contract, so
    // this reconstructs the exact boxed slice write_out leaked.
    drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) });
}

// --- the grant surface (gortyn/1.1 Chunk E) --------------------------------

/// Read one flag column: `count` bytes, nonzero = true. A `uint8_t` column
/// rather than C `bool` because reading arbitrary caller bytes as Rust `bool`
/// would be undefined for any value other than 0/1 — the flag column is the
/// one place a caller-controlled byte becomes a Rust primitive directly.
///
/// # Safety
///
/// `ptr` must be valid for `count` bytes (NULL permitted when `count == 0`).
unsafe fn arg_flag_column(ptr: *const u8, count: usize) -> Result<Vec<bool>, i32> {
    if count == 0 {
        return Ok(Vec::new());
    }
    if ptr.is_null() {
        return Err(PXM_ERR_INVALID_ARGUMENT);
    }
    // SAFETY: valid for `count` bytes per this function's contract.
    Ok(unsafe { std::slice::from_raw_parts(ptr, count) }
        .iter()
        .map(|&flag| flag != 0)
        .collect())
}

/// Read one `size_t` column of `count` elements.
///
/// # Safety
///
/// `ptr` must be valid for `count` elements (NULL permitted when
/// `count == 0`).
unsafe fn arg_usize_column(ptr: *const usize, count: usize) -> Result<Vec<usize>, i32> {
    if count == 0 {
        return Ok(Vec::new());
    }
    if ptr.is_null() {
        return Err(PXM_ERR_INVALID_ARGUMENT);
    }
    // SAFETY: valid for `count` elements per this function's contract.
    Ok(unsafe { std::slice::from_raw_parts(ptr, count) }.to_vec())
}

/// The record-level fields every grant class shares — read once, the same
/// way, by each per-class entry point.
struct GrantRecordHeader {
    grant_id: String,
    subject_user: String,
    seat_device_uuid: String,
    not_before_unix: u64,
    expires_at_unix: u64,
    use_count: Option<u32>,
    human_in_loop: bool,
}

/// # Safety
///
/// Every `(ptr, len)` pair must satisfy the [`arg_slice`] buffer contract.
#[allow(clippy::too_many_arguments)] // the C ABI mirrors the payload's field list
unsafe fn grant_record_header(
    grant_id_utf8: *const u8,
    grant_id_len: usize,
    subject_user_utf8: *const u8,
    subject_user_len: usize,
    seat_device_uuid_utf8: *const u8,
    seat_device_uuid_len: usize,
    not_before_unix: u64,
    expires_at_unix: u64,
    has_use_count: bool,
    use_count: u32,
    human_in_loop: bool,
) -> Result<GrantRecordHeader, i32> {
    // SAFETY: forwarded caller contract on every string buffer.
    unsafe {
        Ok(GrantRecordHeader {
            grant_id: arg_string(grant_id_utf8, grant_id_len)?,
            subject_user: arg_string(subject_user_utf8, subject_user_len)?,
            seat_device_uuid: arg_string(seat_device_uuid_utf8, seat_device_uuid_len)?,
            not_before_unix,
            expires_at_unix,
            // `(has, value)` rather than a sentinel: 0 is a REFUSED value,
            // not an absent one, and the crate must see the difference.
            use_count: has_use_count.then_some(use_count),
            human_in_loop,
        })
    }
}

/// Encode the binding through the production codec, build the mint-shape
/// payload, and return the labeled signing bytes — the one funnel every
/// per-class entry point ends in. `encode_binding` validates and
/// canonicalizes; `grant_record_signing_bytes` stamps and labels.
fn grant_record_bytes_for(
    profile: GrantProfile,
    header: GrantRecordHeader,
    binding: &Binding,
) -> Result<Vec<u8>, i32> {
    let binding_bytes = encode_binding(binding).map_err(|_| PXM_ERR_INVALID_BINDING)?;
    let payload = GrantRecordPayload {
        format_version: profile.format_version(),
        grant_id: header.grant_id,
        subject_user: header.subject_user,
        seat_device_uuid: header.seat_device_uuid,
        class: profile.class(),
        binding: binding_bytes,
        not_before_unix: header.not_before_unix,
        expires_at_unix: header.expires_at_unix,
        use_count: header.use_count,
        human_in_loop: header.human_in_loop,
    };
    grant_record_signing_bytes(profile, payload).map_err(grant_code_for)
}

/// Build the canonical, ready-to-sign SSH-ADMISSION grant-record SIGNING
/// BYTES (`proxenos-mesh-cert`'s `grant_record_signing_bytes` under the v1
/// admission profile). The binding crosses as structured fields — two string
/// columns — never as opaque bytes: `proxenos-grants`' `encode_binding`
/// validates and canonicalizes them inside this call, so the prost binding
/// bytes first exist INSIDE the returned signing bytes. The out-buffer is
/// the exact labeled message to sign (P-256/ECDSA, 64-byte `r||s`); reattach
/// with [`pxm_assemble_grant_record_v1`].
///
/// # Safety
///
/// Buffer, column, and out-parameter contract as in
/// [`pxm_external_snapshot_signing_bytes`].
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)] // the C ABI mirrors the payload + binding fields
pub unsafe extern "C" fn pxm_grant_record_signing_bytes_ssh_admission_v1(
    grant_id_utf8: *const u8,
    grant_id_len: usize,
    subject_user_utf8: *const u8,
    subject_user_len: usize,
    seat_device_uuid_utf8: *const u8,
    seat_device_uuid_len: usize,
    not_before_unix: u64,
    expires_at_unix: u64,
    has_use_count: bool,
    use_count: u32,
    human_in_loop: bool,
    dialer_uuid_ptrs: *const *const u8,
    dialer_uuid_lens: *const usize,
    dialer_count: usize,
    target_service_ptrs: *const *const u8,
    target_service_lens: *const usize,
    target_service_count: usize,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    // SAFETY: the entire caller contract is forwarded verbatim.
    unsafe {
        let header = match grant_record_header(
            grant_id_utf8,
            grant_id_len,
            subject_user_utf8,
            subject_user_len,
            seat_device_uuid_utf8,
            seat_device_uuid_len,
            not_before_unix,
            expires_at_unix,
            has_use_count,
            use_count,
            human_in_loop,
        ) {
            Ok(header) => header,
            Err(code) => return code,
        };
        let binding = match (
            arg_string_column(dialer_uuid_ptrs, dialer_uuid_lens, dialer_count),
            arg_string_column(
                target_service_ptrs,
                target_service_lens,
                target_service_count,
            ),
        ) {
            (Ok(dialer_device_uuids), Ok(target_services)) => {
                Binding::SshAdmissionV1(SshAdmissionBindingV1 {
                    dialer_device_uuids,
                    target_services,
                })
            }
            (Err(code), _) | (_, Err(code)) => return code,
        };
        match grant_record_bytes_for(GRANT_SSH_ADMISSION_PROFILE_V1, header, &binding) {
            Ok(bytes) => write_out(bytes, out_ptr, out_len),
            Err(code) => code,
        }
    }
}

/// Build the canonical, ready-to-sign SSH-SIGNING grant-record SIGNING
/// BYTES. All ten binding dimensions cross structured — four scalar flags
/// and six string columns, one per prost tag — and the wildcard/set
/// exclusivity rules are enforced by the production codec inside this call
/// ([`PXM_ERR_INVALID_BINDING`] on any violation).
///
/// # Safety
///
/// Buffer, column, and out-parameter contract as in
/// [`pxm_external_snapshot_signing_bytes`].
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)] // the C ABI mirrors the payload + binding fields
pub unsafe extern "C" fn pxm_grant_record_signing_bytes_ssh_signing_v1(
    grant_id_utf8: *const u8,
    grant_id_len: usize,
    subject_user_utf8: *const u8,
    subject_user_len: usize,
    seat_device_uuid_utf8: *const u8,
    seat_device_uuid_len: usize,
    not_before_unix: u64,
    expires_at_unix: u64,
    has_use_count: bool,
    use_count: u32,
    human_in_loop: bool,
    allow_self_requester: bool,
    requester_uuid_ptrs: *const *const u8,
    requester_uuid_lens: *const usize,
    requester_count: usize,
    key_fingerprint_ptrs: *const *const u8,
    key_fingerprint_lens: *const usize,
    key_fingerprint_count: usize,
    kind_ptrs: *const *const u8,
    kind_lens: *const usize,
    kind_count: usize,
    any_user: bool,
    user_ptrs: *const *const u8,
    user_lens: *const usize,
    user_count: usize,
    any_destination: bool,
    dest_hostkey_fingerprint_ptrs: *const *const u8,
    dest_hostkey_fingerprint_lens: *const usize,
    dest_hostkey_fingerprint_count: usize,
    allow_unbound_destination: bool,
    sshsig_namespace_ptrs: *const *const u8,
    sshsig_namespace_lens: *const usize,
    sshsig_namespace_count: usize,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    // SAFETY: the entire caller contract is forwarded verbatim.
    unsafe {
        let header = match grant_record_header(
            grant_id_utf8,
            grant_id_len,
            subject_user_utf8,
            subject_user_len,
            seat_device_uuid_utf8,
            seat_device_uuid_len,
            not_before_unix,
            expires_at_unix,
            has_use_count,
            use_count,
            human_in_loop,
        ) {
            Ok(header) => header,
            Err(code) => return code,
        };
        let columns = (
            arg_string_column(requester_uuid_ptrs, requester_uuid_lens, requester_count),
            arg_string_column(
                key_fingerprint_ptrs,
                key_fingerprint_lens,
                key_fingerprint_count,
            ),
            arg_string_column(kind_ptrs, kind_lens, kind_count),
            arg_string_column(user_ptrs, user_lens, user_count),
            arg_string_column(
                dest_hostkey_fingerprint_ptrs,
                dest_hostkey_fingerprint_lens,
                dest_hostkey_fingerprint_count,
            ),
            arg_string_column(
                sshsig_namespace_ptrs,
                sshsig_namespace_lens,
                sshsig_namespace_count,
            ),
        );
        let binding = match columns {
            (
                Ok(requester_device_uuids),
                Ok(key_fingerprints),
                Ok(kinds),
                Ok(users),
                Ok(dest_hostkey_fingerprints),
                Ok(sshsig_namespaces),
            ) => Binding::SshSigningV1(SshSigningBindingV1 {
                allow_self_requester,
                requester_device_uuids,
                key_fingerprints,
                kinds,
                any_user,
                users,
                any_destination,
                dest_hostkey_fingerprints,
                allow_unbound_destination,
                sshsig_namespaces,
            }),
            (Err(code), ..)
            | (_, Err(code), ..)
            | (_, _, Err(code), ..)
            | (_, _, _, Err(code), ..)
            | (_, _, _, _, Err(code), _)
            | (_, _, _, _, _, Err(code)) => return code,
        };
        match grant_record_bytes_for(GRANT_SSH_SIGNING_PROFILE_V1, header, &binding) {
            Ok(bytes) => write_out(bytes, out_ptr, out_len),
            Err(code) => code,
        }
    }
}

/// Build the canonical, ready-to-sign INFERENCE-EGRESS grant-record SIGNING
/// BYTES. Provider scopes cross as SCOPE-LEVEL COLUMNS of `scope_count`
/// elements (provider strings; `any_endpoint_host` flags; endpoint-host
/// strings, empty when the flag is set; `any_model` flags; per-scope model
/// counts) plus ONE FLATTENED model column of `model_total` strings consumed
/// left-to-right by the per-scope counts — the counts must sum to
/// `model_total` exactly ([`PXM_ERR_INVALID_ARGUMENT`] otherwise, before any
/// crate call). Flag columns are `uint8_t` (nonzero = true).
///
/// # Safety
///
/// Buffer, column, and out-parameter contract as in
/// [`pxm_external_snapshot_signing_bytes`]; the flag and count columns must
/// each be valid for their declared element counts.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)] // the C ABI mirrors the payload + binding fields
pub unsafe extern "C" fn pxm_grant_record_signing_bytes_inference_egress_v1(
    grant_id_utf8: *const u8,
    grant_id_len: usize,
    subject_user_utf8: *const u8,
    subject_user_len: usize,
    seat_device_uuid_utf8: *const u8,
    seat_device_uuid_len: usize,
    not_before_unix: u64,
    expires_at_unix: u64,
    has_use_count: bool,
    use_count: u32,
    human_in_loop: bool,
    scope_provider_ptrs: *const *const u8,
    scope_provider_lens: *const usize,
    scope_any_endpoint_host_flags: *const u8,
    scope_endpoint_host_ptrs: *const *const u8,
    scope_endpoint_host_lens: *const usize,
    scope_any_model_flags: *const u8,
    scope_model_counts: *const usize,
    scope_count: usize,
    model_ptrs: *const *const u8,
    model_lens: *const usize,
    model_total: usize,
    any_request_class: bool,
    request_class_ptrs: *const *const u8,
    request_class_lens: *const usize,
    request_class_count: usize,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    // SAFETY: the entire caller contract is forwarded verbatim.
    unsafe {
        let header = match grant_record_header(
            grant_id_utf8,
            grant_id_len,
            subject_user_utf8,
            subject_user_len,
            seat_device_uuid_utf8,
            seat_device_uuid_len,
            not_before_unix,
            expires_at_unix,
            has_use_count,
            use_count,
            human_in_loop,
        ) {
            Ok(header) => header,
            Err(code) => return code,
        };
        let parts = (
            arg_string_column(scope_provider_ptrs, scope_provider_lens, scope_count),
            arg_flag_column(scope_any_endpoint_host_flags, scope_count),
            arg_string_column(
                scope_endpoint_host_ptrs,
                scope_endpoint_host_lens,
                scope_count,
            ),
            arg_flag_column(scope_any_model_flags, scope_count),
            arg_usize_column(scope_model_counts, scope_count),
            arg_string_column(model_ptrs, model_lens, model_total),
            arg_string_column(request_class_ptrs, request_class_lens, request_class_count),
        );
        let (providers, any_hosts, hosts, any_models, model_counts, models, request_classes) =
            match parts {
                (
                    Ok(providers),
                    Ok(any_hosts),
                    Ok(hosts),
                    Ok(any_models),
                    Ok(model_counts),
                    Ok(models),
                    Ok(request_classes),
                ) => (
                    providers,
                    any_hosts,
                    hosts,
                    any_models,
                    model_counts,
                    models,
                    request_classes,
                ),
                (Err(code), ..)
                | (_, Err(code), ..)
                | (_, _, Err(code), ..)
                | (_, _, _, Err(code), ..)
                | (_, _, _, _, Err(code), ..)
                | (_, _, _, _, _, Err(code), _)
                | (_, _, _, _, _, _, Err(code)) => return code,
            };
        // The flattened column must be consumed EXACTLY: a mismatched total
        // would silently shift every later scope's model set — refused here,
        // before any crate call, as the marshaling error it is.
        let Some(counted_models) = model_counts
            .iter()
            .try_fold(0usize, |total, &count| total.checked_add(count))
        else {
            return PXM_ERR_INVALID_ARGUMENT;
        };
        if counted_models != model_total {
            return PXM_ERR_INVALID_ARGUMENT;
        }
        let mut provider_scopes = Vec::with_capacity(scope_count);
        let mut model_cursor = 0usize;
        for i in 0..scope_count {
            let Some(model_end) = model_cursor.checked_add(model_counts[i]) else {
                return PXM_ERR_INVALID_ARGUMENT;
            };
            let Some(scope_models) = models.get(model_cursor..model_end) else {
                return PXM_ERR_INVALID_ARGUMENT;
            };
            provider_scopes.push(ProviderScopeV1 {
                provider: providers[i].clone(),
                any_endpoint_host: any_hosts[i],
                endpoint_host: hosts[i].clone(),
                any_model: any_models[i],
                models: scope_models.to_vec(),
            });
            model_cursor = model_end;
        }
        let binding = Binding::InferenceEgressV1(InferenceEgressBindingV1 {
            provider_scopes,
            any_request_class,
            request_classes,
        });
        match grant_record_bytes_for(GRANT_INFERENCE_EGRESS_PROFILE_V1, header, &binding) {
            Ok(bytes) => write_out(bytes, out_ptr, out_len),
            Err(code) => code,
        }
    }
}

/// Assemble an ENCODED GrantRecord from the exact signing bytes (one of the
/// three per-class builders) and the platform's 64-byte `r||s` signature.
/// `class` is the wire discriminant (1 = ssh-admission, 2 = ssh-signing,
/// 3 = inference-egress); the resolved v1 profile's label is validated and
/// stripped ([`PXM_ERR_SIGNING_BYTES_LABEL`] on a stale or cross-typed
/// signer output). Marshaling validation, not trust: `verify_grant_set` on
/// the consuming seat is the one validator.
///
/// # Safety
///
/// Buffer and out-parameter contract as in
/// [`pxm_external_cert_signing_bytes_se`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pxm_assemble_grant_record_v1(
    grant_class: u32,
    signing_bytes: *const u8,
    signing_bytes_len: usize,
    sig64: *const u8,
    sig64_len: usize,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    // SAFETY: forwarded caller contract on every buffer.
    unsafe {
        let profile = match resolve_grant_profile(grant_class, GRANT_FORMAT_VERSION_V1) {
            Ok(profile) => profile,
            Err(err) => return grant_code_for(err),
        };
        let signing = match arg_slice(signing_bytes, signing_bytes_len) {
            Ok(bytes) => bytes.to_vec(),
            Err(code) => return code,
        };
        let sig = match arg_slice(sig64, sig64_len) {
            Ok(bytes) => bytes.to_vec(),
            Err(code) => return code,
        };
        match assemble_grant_record(profile, signing, sig) {
            Ok(record) => write_out(record.encode_to_vec(), out_ptr, out_len),
            Err(err) => grant_code_for(err),
        }
    }
}

/// Build the canonical, ready-to-sign GRANT-SET SIGNING BYTES over
/// `record_count` ENCODED GrantRecords ([`pxm_assemble_grant_record_v1`]
/// outputs). The crate stamps the set format version and the authority claim
/// (`root_pub_sec1`, the signer's own public key), enforces the seq wire
/// range, the record ceiling, grant-id uniqueness, and the refresh-cadence
/// rule, and prefixes the set domain label.
///
/// **There is no scope parameter, deliberately**: one set per fleet is the
/// composed default (ratified at the Chunk D spike close), so a
/// seat-scoped set is structurally inexpressible through this ABI — a
/// scoped builder is a future NEW entry point at the recorded
/// at-rest-exposure trigger, never a parameter here.
///
/// `seq` is the SIGNER'S `last_signed_seq + 1` from its own baseline — the
/// stateful anti-brick rule lives with the caller's baseline arithmetic and
/// the crate's wire-range check backs it, never replaces it.
/// `refresh_interval_secs` crosses as `(has, value)`; zero is a REFUSED
/// value, not an absent one.
///
/// # Safety
///
/// Buffer, column, and out-parameter contract as in
/// [`pxm_external_snapshot_signing_bytes`].
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)] // the C ABI mirrors the builder's inputs
pub unsafe extern "C" fn pxm_grant_set_signing_bytes_v1(
    seq: u64,
    issued_at_unix: u64,
    has_refresh_interval: bool,
    refresh_interval_secs: u64,
    record_ptrs: *const *const u8,
    record_lens: *const usize,
    record_count: usize,
    root_pub_sec1: *const u8,
    root_pub_sec1_len: usize,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    // SAFETY: every raw access forwards this function's caller contract.
    unsafe {
        let mut records = Vec::with_capacity(record_count);
        if record_count > 0 {
            if record_ptrs.is_null() || record_lens.is_null() {
                return PXM_ERR_INVALID_ARGUMENT;
            }
            let ptrs = std::slice::from_raw_parts(record_ptrs, record_count);
            let lens = std::slice::from_raw_parts(record_lens, record_count);
            for (&ptr, &len) in ptrs.iter().zip(lens) {
                let bytes = match arg_slice(ptr, len) {
                    Ok(bytes) => bytes,
                    Err(code) => return code,
                };
                records.push(match GrantRecord::decode(bytes) {
                    Ok(record) => record,
                    Err(_) => return PXM_ERR_BAD_GRANT_RECORD_BYTES,
                });
            }
        }
        let root_pub = match arg_slice(root_pub_sec1, root_pub_sec1_len) {
            Ok(bytes) => bytes,
            Err(code) => return code,
        };
        match grant_set_signing_bytes(
            GRANT_SET_PROFILE_V1,
            seq,
            issued_at_unix,
            None,
            has_refresh_interval.then_some(refresh_interval_secs),
            records,
            root_pub,
        ) {
            Ok(bytes) => write_out(bytes, out_ptr, out_len),
            Err(err) => grant_code_for(err),
        }
    }
}

/// Assemble an ENCODED GrantSet from the exact signing bytes
/// ([`pxm_grant_set_signing_bytes_v1`]) and the platform's 64-byte `r||s`
/// signature over them. Validates + strips the set domain label —
/// `verify_grant_set` on the consuming seat is the one validator.
///
/// # Safety
///
/// Buffer and out-parameter contract as in
/// [`pxm_external_cert_signing_bytes_se`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pxm_assemble_grant_set_v1(
    signing_bytes: *const u8,
    signing_bytes_len: usize,
    sig64: *const u8,
    sig64_len: usize,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    // SAFETY: forwarded caller contract on every buffer.
    unsafe {
        let signing = match arg_slice(signing_bytes, signing_bytes_len) {
            Ok(bytes) => bytes.to_vec(),
            Err(code) => return code,
        };
        let sig = match arg_slice(sig64, sig64_len) {
            Ok(bytes) => bytes.to_vec(),
            Err(code) => return code,
        };
        match assemble_grant_set(GRANT_SET_PROFILE_V1, signing, sig) {
            Ok(set) => write_out(set.encode_to_vec(), out_ptr, out_len),
            Err(err) => grant_code_for(err),
        }
    }
}

// --- the relay set rule (release-readiness rr-relay-inputs-1) ---------------

/// Check a relay set against the crate's mint rule
/// (`proxenos_mesh_cert::relay_set_input_errors`, the ONE rule every door
/// applies), given as three parallel string columns like
/// [`pxm_external_snapshot_signing_bytes`]'s. The phone's request decode calls
/// this before the approval screen, so the doors refuse the same sets by
/// construction and a refused entry never reaches a person or the signing
/// step.
///
/// On `PXM_OK`: `*out_position` is the first refused entry's 1-based position
/// and the out-buffer the crate's reason as UTF-8, which never carries an
/// entry's text; when the set passes, `*out_position` is 0 and the buffer
/// EMPTY. Release the buffer with [`pxm_buf_free`] either way.
/// `PXM_ERR_INVALID_ARGUMENT` (out-params untouched) means a NULL pointer,
/// out-params that overlap, or a string that is not UTF-8.
///
/// # Safety
///
/// The columns satisfy [`pxm_external_snapshot_signing_bytes`]'s relay-column
/// contract; `out_position`, `out_ptr` and `out_len` must be valid for writes
/// and distinct, non-overlapping objects (overlapping ones are refused).
/// The refusal compares addresses only: one object reached at two addresses
/// (mapped twice) is not detected, and breaks this contract.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)] // three columns, as the snapshot export
pub unsafe extern "C" fn pxm_relay_set_input_error(
    relay_name_ptrs: *const *const u8,
    relay_name_lens: *const usize,
    relay_url_ptrs: *const *const u8,
    relay_url_lens: *const usize,
    relay_region_ptrs: *const *const u8,
    relay_region_lens: *const usize,
    relay_count: usize,
    out_position: *mut usize,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    if out_position.is_null() || out_ptr.is_null() || out_len.is_null() {
        return PXM_ERR_INVALID_ARGUMENT;
    }
    // Three out-params, so three pairs that could alias: a length written
    // over by the position would hand pxm_buf_free the wrong allocation size.
    // Refused before any write; reordering the writes would instead return a
    // wrong position silently.
    let span = |p: usize, n: usize| (p, p.saturating_add(n));
    let position_span = span(out_position.addr(), size_of::<usize>());
    let ptr_span = span(out_ptr.addr(), size_of::<*mut u8>());
    let len_span = span(out_len.addr(), size_of::<usize>());
    let overlap = |a: (usize, usize), b: (usize, usize)| a.0 < b.1 && b.0 < a.1;
    if overlap(position_span, ptr_span)
        || overlap(position_span, len_span)
        || overlap(ptr_span, len_span)
    {
        return PXM_ERR_INVALID_ARGUMENT;
    }
    // SAFETY: every arg_*/write_out call and the position write forward this
    // function's caller contract.
    unsafe {
        let names = match arg_string_column(relay_name_ptrs, relay_name_lens, relay_count) {
            Ok(column) => column,
            Err(code) => return code,
        };
        let urls = match arg_string_column(relay_url_ptrs, relay_url_lens, relay_count) {
            Ok(column) => column,
            Err(code) => return code,
        };
        let regions = match arg_string_column(relay_region_ptrs, relay_region_lens, relay_count) {
            Ok(column) => column,
            Err(code) => return code,
        };
        let relays: Vec<RelayEntry> = names
            .into_iter()
            .zip(urls)
            .zip(regions)
            .map(|((name, url), region)| RelayEntry {
                name,
                url,
                roles: 0,
                region,
            })
            .collect();
        let (position, reason) = relay_set_input_errors(&relays)
            .into_iter()
            .next()
            .unwrap_or_default();
        let code = write_out(reason.into_bytes(), out_ptr, out_len);
        if code == PXM_OK {
            *out_position = position;
        }
        code
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::signature::Signer;
    use p256::ecdsa::{Signature, SigningKey};
    use proxenos_mesh_cert::{
        AuthorizedSet, CERT_DOMAIN_LABEL_V3, KEY_PROVENANCE_SE, RELAY_ROLE_RELAY, SignedSnapshot,
        VerifierPolicy, verify_cert,
    };

    const NOW: u64 = 1_800_000_000;

    /// A canonical device UUID (ADR 0030's format-v3 grammar). These fixtures
    /// carried `"device-x"`-style names until the grammar landed; this suite
    /// was its own gate, run by no CI lane until `ios` (2026-10-08), so the
    /// drift went unseen.
    const DEVICE_X: &str = "00000000-0000-4000-8000-00000000de78";

    /// A real capability key derived from a repeated-byte seed — the crate now
    /// requires tag 9 to be an Ed25519 point of exactly prime order, which a
    /// filler pattern is not. Mirrors `fixture_capability_pub` in the freeze
    /// table and `fixtureCapabilityPub` in the Swift suite.
    fn fixture_capability_pub(seed_byte: u8) -> Vec<u8> {
        proxenos_mesh_cert::CapabilityKey::from_seed(&[seed_byte; 32])
            .public_bytes()
            .to_vec()
    }

    /// Copy a shim out-buffer to a Vec and release it through the ABI.
    fn take(ptr: *mut u8, len: usize) -> Vec<u8> {
        // SAFETY: (ptr, len) came from a successful pxm_* out-parameter.
        let bytes = unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec();
        // SAFETY: released exactly once, right here.
        unsafe { pxm_buf_free(ptr, len) };
        bytes
    }

    /// Drive the cert entry point exactly as a C caller would.
    fn se_signing_bytes_via_abi(
        endpoint: &[u8],
        device: &str,
        capability: &[u8],
        issuer: &[u8],
    ) -> Result<Vec<u8>, i32> {
        let mut out: *mut u8 = std::ptr::null_mut();
        let mut out_len: usize = 0;
        // SAFETY: every (ptr, len) pair below describes a live Rust slice.
        let code = unsafe {
            pxm_external_cert_signing_bytes_se(
                endpoint.as_ptr(),
                endpoint.len(),
                device.as_ptr(),
                device.len(),
                b"operator".as_ptr(),
                b"operator".len(),
                b"member".as_ptr(),
                b"member".len(),
                1,
                NOW - 3600,
                NOW + 3600,
                if capability.is_empty() {
                    std::ptr::null()
                } else {
                    capability.as_ptr()
                },
                capability.len(),
                issuer.as_ptr(),
                issuer.len(),
                &mut out,
                &mut out_len,
            )
        };
        if code != PXM_OK {
            return Err(code);
        }
        Ok(take(out, out_len))
    }

    /// Drive the snapshot entry point exactly as a C caller would: encoded
    /// certs + the relay set as three parallel string columns.
    fn snapshot_signing_bytes_via_abi(
        epoch: u64,
        cert_bufs: &[Vec<u8>],
        relays: &[(&str, &str, &str)],
        issuer: &[u8],
    ) -> Result<Vec<u8>, i32> {
        let cert_ptrs: Vec<*const u8> = cert_bufs.iter().map(|c| c.as_ptr()).collect();
        let cert_lens: Vec<usize> = cert_bufs.iter().map(Vec::len).collect();
        let name_ptrs: Vec<*const u8> = relays.iter().map(|(n, _, _)| n.as_ptr()).collect();
        let name_lens: Vec<usize> = relays.iter().map(|(n, _, _)| n.len()).collect();
        let url_ptrs: Vec<*const u8> = relays.iter().map(|(_, u, _)| u.as_ptr()).collect();
        let url_lens: Vec<usize> = relays.iter().map(|(_, u, _)| u.len()).collect();
        let region_ptrs: Vec<*const u8> = relays.iter().map(|(_, _, r)| r.as_ptr()).collect();
        let region_lens: Vec<usize> = relays.iter().map(|(_, _, r)| r.len()).collect();

        let mut out: *mut u8 = std::ptr::null_mut();
        let mut out_len: usize = 0;
        // SAFETY: every array is live for its declared count; every element
        // is a live buffer; out-pointers valid.
        let code = unsafe {
            pxm_external_snapshot_signing_bytes(
                epoch,
                cert_ptrs.as_ptr(),
                cert_lens.as_ptr(),
                cert_bufs.len(),
                name_ptrs.as_ptr(),
                name_lens.as_ptr(),
                url_ptrs.as_ptr(),
                url_lens.as_ptr(),
                region_ptrs.as_ptr(),
                region_lens.as_ptr(),
                relays.len(),
                issuer.as_ptr(),
                issuer.len(),
                &mut out,
                &mut out_len,
            )
        };
        if code != PXM_OK {
            return Err(code);
        }
        Ok(take(out, out_len))
    }

    fn assemble_via_abi(
        entry: unsafe extern "C" fn(
            *const u8,
            usize,
            *const u8,
            usize,
            *mut *mut u8,
            *mut usize,
        ) -> i32,
        signing_bytes: &[u8],
        sig: &[u8],
    ) -> Result<Vec<u8>, i32> {
        let mut out: *mut u8 = std::ptr::null_mut();
        let mut out_len: usize = 0;
        // SAFETY: live slices in, valid out-pointers.
        let code = unsafe {
            entry(
                signing_bytes.as_ptr(),
                signing_bytes.len(),
                sig.as_ptr(),
                sig.len(),
                &mut out,
                &mut out_len,
            )
        };
        if code != PXM_OK {
            return Err(code);
        }
        Ok(take(out, out_len))
    }

    #[test]
    fn abi_round_trip_with_relays_verifies_under_production() {
        let signer = <SigningKey as p256::elliptic_curve::Generate>::generate();
        let issuer = signer.verifying_key().to_sec1_bytes().to_vec();
        let a = [1u8; 32];
        let b = [2u8; 32];

        let mut cert_bufs = Vec::new();
        for (id, dev) in [
            (a, "00000000-0000-4000-8000-00000000de0a"),
            (b, "00000000-0000-4000-8000-00000000de0b"),
        ] {
            let signing_bytes = se_signing_bytes_via_abi(&id, dev, &[], &issuer).unwrap();
            let sig: Signature = signer.sign(&signing_bytes);
            cert_bufs.push(
                assemble_via_abi(
                    pxm_assemble_cert_from_signing_bytes,
                    &signing_bytes,
                    &sig.to_bytes(),
                )
                .unwrap(),
            );
        }

        // Each assembled cert verifies under Production, provenance se.
        for buf in &cert_bufs {
            let cert = DeviceCert::decode(buf.as_slice()).unwrap();
            let payload = verify_cert(&cert, &issuer, NOW, VerifierPolicy::Production).unwrap();
            assert_eq!(payload.key_provenance, KEY_PROVENANCE_SE);
        }

        // Snapshot over the encoded certs + one relay entry (empty region =
        // unspecified is the second entry's shape).
        let relays = [
            ("fsn1", "https://fsn1.relay.proxenos.systems", "eu-fsn1"),
            ("hel1", "https://hel1.relay.proxenos.systems", ""),
        ];
        let signing_bytes =
            snapshot_signing_bytes_via_abi(1, &cert_bufs, &relays, &issuer).unwrap();
        let sig: Signature = signer.sign(&signing_bytes);
        let snap_buf = assemble_via_abi(
            pxm_assemble_snapshot_from_signing_bytes,
            &signing_bytes,
            &sig.to_bytes(),
        )
        .unwrap();

        let snapshot = SignedSnapshot::decode(snap_buf.as_slice()).unwrap();
        let set = AuthorizedSet::from_snapshot(&snapshot, &issuer, NOW, VerifierPolicy::Production)
            .unwrap();
        assert_eq!((set.len(), set.epoch()), (2, 1));
        assert!(set.contains(&a) && set.contains(&b));
        // The ceiling crossed the ABI intact, roles stamped by the crate.
        assert_eq!(set.relays().len(), 2);
        assert_eq!(set.relays()[0].name, "fsn1");
        assert_eq!(set.relays()[0].roles, RELAY_ROLE_RELAY);
        assert_eq!(set.relays()[0].region, "eu-fsn1");
        assert_eq!(set.relays()[1].name, "hel1");
        assert_eq!(set.relays()[1].region, "");
    }

    #[test]
    fn abi_bytes_match_the_crate_builder_exactly() {
        // Marshaling adds NOTHING: the ABI output is byte-identical to a
        // direct crate call over the same fields.
        let signer = <SigningKey as p256::elliptic_curve::Generate>::generate();
        let issuer = signer.verifying_key().to_sec1_bytes().to_vec();
        let via_abi =
            se_signing_bytes_via_abi(&[7u8; 32], DEVICE_X, &fixture_capability_pub(9), &issuer)
                .unwrap();
        let via_crate = external_cert_signing_bytes(
            CertPayload {
                endpoint_id: [7u8; 32].to_vec(),
                device_uuid: DEVICE_X.to_string(),
                user_id: "operator".to_string(),
                role: "member".to_string(),
                chain_depth: 1,
                allowed_routes: vec![],
                not_after_unix: NOW + 3600,
                format_version: 0,
                capability_pubkey: fixture_capability_pub(9),
                transport_key_kind: 0,
                not_before_unix: NOW - 3600,
                key_provenance: 0,
                issuer_key_sec1: vec![],
            },
            ExternalKeyCustody::SecureEnclave,
            &issuer,
        )
        .unwrap();
        assert_eq!(via_abi, via_crate);
        // And the signing bytes ARE the labeled message.
        assert!(via_abi.starts_with(CERT_DOMAIN_LABEL_V3));

        // Snapshot parity over the same relay set.
        let relays = [("fsn1", "https://fsn1.relay.proxenos.systems", "eu-fsn1")];
        let via_abi = snapshot_signing_bytes_via_abi(3, &[], &relays, &issuer).unwrap();
        let via_crate = proxenos_mesh_cert::external_snapshot_signing_bytes(
            3,
            &[],
            None,
            &[RelayEntry {
                name: "fsn1".to_string(),
                url: "https://fsn1.relay.proxenos.systems".to_string(),
                roles: 0,
                region: "eu-fsn1".to_string(),
            }],
            &issuer,
        )
        .unwrap();
        assert_eq!(via_abi, via_crate);
    }

    #[test]
    fn error_codes_map_the_guards() {
        let signer = <SigningKey as p256::elliptic_curve::Generate>::generate();
        let issuer = signer.verifying_key().to_sec1_bytes().to_vec();
        let id = [5u8; 32];

        // The crate's fail-fast guards, through the ABI.
        assert_eq!(
            se_signing_bytes_via_abi(&id, DEVICE_X, &[], b"not-a-sec1-key"),
            Err(PXM_ERR_BAD_ROOT_KEY)
        );
        assert_eq!(
            se_signing_bytes_via_abi(&id, DEVICE_X, &id, &issuer),
            Err(PXM_ERR_UNIFIED_KEY_SLOTS)
        );
        assert_eq!(
            se_signing_bytes_via_abi(&id, "not-a-uuid", &[], &issuer),
            Err(PXM_ERR_NON_CANONICAL_DEVICE_UUID)
        );

        // The weak-capability-key refusal: the phone mints THROUGH this ABI,
        // so this arm is what stops a composer-supplied low-order or
        // mixed-order slot from being signed — the confirmation words render
        // one exactly like a sound key, so there is no second line here.
        for slot in [
            // identity (order 1) — the zero-work forgery case
            {
                let mut b = [0u8; 32];
                b[0] = 1;
                b.to_vec()
            },
            // all-zeros decompresses to a point of order 4
            vec![0u8; 32],
            // right length, not a curve point at all
            vec![0xFFu8; 32],
            // wrong length
            vec![0xABu8; 16],
        ] {
            assert_eq!(
                se_signing_bytes_via_abi(&id, DEVICE_X, &slot, &issuer),
                Err(PXM_ERR_WEAK_CAPABILITY_KEY),
                "slot {slot:02x?}"
            );
        }
        // An honest key passes the same door.
        assert!(
            se_signing_bytes_via_abi(&id, DEVICE_X, &fixture_capability_pub(9), &issuer).is_ok()
        );

        // The relay mint-validation refusal (byzantion/5.2): a non-https
        // URL refuses with the appended code.
        assert_eq!(
            snapshot_signing_bytes_via_abi(
                1,
                &[],
                &[("bad", "http://plain.example.com", "")],
                &issuer
            ),
            Err(PXM_ERR_INVALID_RELAY_ENTRY)
        );

        // The label validation at assembly (byzantion/5.2): cert signing
        // bytes are not snapshot signing bytes, and bare payload bytes (a
        // stale v1-era signer) refuse too.
        let cert_signing = se_signing_bytes_via_abi(&id, DEVICE_X, &[], &issuer).unwrap();
        let sig: Signature = signer.sign(&cert_signing);
        assert_eq!(
            assemble_via_abi(
                pxm_assemble_snapshot_from_signing_bytes,
                &cert_signing,
                &sig.to_bytes(),
            ),
            Err(PXM_ERR_SIGNING_BYTES_LABEL)
        );
        let bare = &cert_signing[CERT_DOMAIN_LABEL_V3.len()..];
        assert_eq!(
            assemble_via_abi(pxm_assemble_cert_from_signing_bytes, bare, &sig.to_bytes()),
            Err(PXM_ERR_SIGNING_BYTES_LABEL)
        );

        // Marshaling-layer refusals: NULL required buffer, invalid UTF-8.
        let mut out: *mut u8 = std::ptr::null_mut();
        let mut out_len: usize = 0;
        // SAFETY: a deliberately-NULL endpoint with len > 0 must be REFUSED
        // before any read; every other buffer is live.
        let code = unsafe {
            pxm_external_cert_signing_bytes_se(
                std::ptr::null(),
                32,
                b"d".as_ptr(),
                1,
                b"u".as_ptr(),
                1,
                b"r".as_ptr(),
                1,
                1,
                0,
                NOW,
                std::ptr::null(),
                0,
                issuer.as_ptr(),
                issuer.len(),
                &mut out,
                &mut out_len,
            )
        };
        assert_eq!(code, PXM_ERR_INVALID_ARGUMENT);
        let bad_utf8 = [0xffu8, 0xfe];
        // SAFETY: all buffers live; the device string is deliberately not
        // UTF-8.
        let code = unsafe {
            pxm_external_cert_signing_bytes_se(
                id.as_ptr(),
                id.len(),
                bad_utf8.as_ptr(),
                bad_utf8.len(),
                b"u".as_ptr(),
                1,
                b"r".as_ptr(),
                1,
                1,
                0,
                NOW,
                std::ptr::null(),
                0,
                issuer.as_ptr(),
                issuer.len(),
                &mut out,
                &mut out_len,
            )
        };
        assert_eq!(code, PXM_ERR_INVALID_ARGUMENT);

        // A cert buffer that is not an encoded DeviceCert.
        let garbage = [0xffu8; 8];
        let ptrs = [garbage.as_ptr()];
        let lens = [garbage.len()];
        // SAFETY: arrays and buffers live for one element; NULL relay
        // columns are legal at relay_count == 0; out-ptrs valid.
        let code = unsafe {
            pxm_external_snapshot_signing_bytes(
                1,
                ptrs.as_ptr(),
                lens.as_ptr(),
                1,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                issuer.as_ptr(),
                issuer.len(),
                &mut out,
                &mut out_len,
            )
        };
        assert_eq!(code, PXM_ERR_BAD_CERT_BYTES);

        // NULL relay columns with relay_count > 0 are refused before any
        // read.
        // SAFETY: cert_count == 0, so the NULL cert columns are legal; the
        // NULL relay columns are refused before any read; the issuer slice
        // lives for the call; out-ptrs valid.
        let code = unsafe {
            pxm_external_snapshot_signing_bytes(
                1,
                std::ptr::null(),
                std::ptr::null(),
                0,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                1,
                issuer.as_ptr(),
                issuer.len(),
                &mut out,
                &mut out_len,
            )
        };
        assert_eq!(code, PXM_ERR_INVALID_ARGUMENT);
    }

    // --- the grant surface (gortyn/1.1 Chunk E) ---

    use proxenos_mesh_cert::{
        GRANT_SET_DOMAIN_LABEL_V1, GRANT_SET_MAX_SEQ, GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1,
        GrantSet, verify_grant_set,
    };

    const SUBJECT_USER: &str = "123e4567-e89b-12d3-a456-426614174000";
    const GRANT_KEY_FP: &str = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

    /// A string column as the two parallel arrays the ABI takes.
    fn col(items: &[&str]) -> (Vec<*const u8>, Vec<usize>) {
        (
            items.iter().map(|s| s.as_ptr()).collect(),
            items.iter().map(|s| s.len()).collect(),
        )
    }

    /// The shared record-header fixture values: `(nbf, exp)` one hour around
    /// NOW, uncounted, no human-in-loop mark.
    const NBF: u64 = NOW - 3_600;
    const EXP: u64 = NOW + 3_600;

    #[allow(clippy::too_many_arguments)]
    fn admission_via_abi(
        id: &str,
        nbf: u64,
        exp: u64,
        use_count: Option<u32>,
        dialers: &[&str],
        services: &[&str],
    ) -> Result<Vec<u8>, i32> {
        let (dialer_ptrs, dialer_lens) = col(dialers);
        let (service_ptrs, service_lens) = col(services);
        let mut out: *mut u8 = std::ptr::null_mut();
        let mut out_len: usize = 0;
        // SAFETY: every array/buffer below describes live Rust data.
        let code = unsafe {
            pxm_grant_record_signing_bytes_ssh_admission_v1(
                id.as_ptr(),
                id.len(),
                SUBJECT_USER.as_ptr(),
                SUBJECT_USER.len(),
                DEVICE_X.as_ptr(),
                DEVICE_X.len(),
                nbf,
                exp,
                use_count.is_some(),
                use_count.unwrap_or(0),
                false,
                dialer_ptrs.as_ptr(),
                dialer_lens.as_ptr(),
                dialers.len(),
                service_ptrs.as_ptr(),
                service_lens.as_ptr(),
                services.len(),
                &mut out,
                &mut out_len,
            )
        };
        if code != PXM_OK {
            return Err(code);
        }
        Ok(take(out, out_len))
    }

    fn signing_via_abi(id: &str, key_fps: &[&str]) -> Result<Vec<u8>, i32> {
        let (req_ptrs, req_lens) = col(&[]);
        let (fp_ptrs, fp_lens) = col(key_fps);
        let (kind_ptrs, kind_lens) = col(&["userauth"]);
        let (user_ptrs, user_lens) = col(&[]);
        let (dest_ptrs, dest_lens) = col(&[]);
        let (ns_ptrs, ns_lens) = col(&[]);
        let mut out: *mut u8 = std::ptr::null_mut();
        let mut out_len: usize = 0;
        // SAFETY: every array/buffer below describes live Rust data.
        let code = unsafe {
            pxm_grant_record_signing_bytes_ssh_signing_v1(
                id.as_ptr(),
                id.len(),
                SUBJECT_USER.as_ptr(),
                SUBJECT_USER.len(),
                DEVICE_X.as_ptr(),
                DEVICE_X.len(),
                NBF,
                EXP,
                true,
                500,
                true,
                true, // allow_self_requester
                req_ptrs.as_ptr(),
                req_lens.as_ptr(),
                0,
                fp_ptrs.as_ptr(),
                fp_lens.as_ptr(),
                key_fps.len(),
                kind_ptrs.as_ptr(),
                kind_lens.as_ptr(),
                1,
                true, // any_user
                user_ptrs.as_ptr(),
                user_lens.as_ptr(),
                0,
                true, // any_destination
                dest_ptrs.as_ptr(),
                dest_lens.as_ptr(),
                0,
                false, // allow_unbound_destination
                ns_ptrs.as_ptr(),
                ns_lens.as_ptr(),
                0,
                &mut out,
                &mut out_len,
            )
        };
        if code != PXM_OK {
            return Err(code);
        }
        Ok(take(out, out_len))
    }

    /// Two scopes through the flattened-model column: `(provider, host or
    /// any, models or any)` per scope; per-scope counts consume the one
    /// model column left to right.
    fn egress_via_abi(
        id: &str,
        scopes: &[(&str, Option<&str>, &[&str])],
        classes: &[&str],
        model_total_override: Option<usize>,
    ) -> Result<Vec<u8>, i32> {
        let providers: Vec<&str> = scopes.iter().map(|(p, _, _)| *p).collect();
        let any_hosts: Vec<u8> = scopes
            .iter()
            .map(|(_, h, _)| u8::from(h.is_none()))
            .collect();
        let hosts: Vec<&str> = scopes.iter().map(|(_, h, _)| h.unwrap_or("")).collect();
        let any_models: Vec<u8> = scopes
            .iter()
            .map(|(_, _, m)| u8::from(m.is_empty()))
            .collect();
        let model_counts: Vec<usize> = scopes.iter().map(|(_, _, m)| m.len()).collect();
        let flat_models: Vec<&str> = scopes
            .iter()
            .flat_map(|(_, _, m)| m.iter().copied())
            .collect();
        let (provider_ptrs, provider_lens) = col(&providers);
        let (host_ptrs, host_lens) = col(&hosts);
        let (model_ptrs, model_lens) = col(&flat_models);
        let (class_ptrs, class_lens) = col(classes);
        let mut out: *mut u8 = std::ptr::null_mut();
        let mut out_len: usize = 0;
        // SAFETY: every array/buffer below describes live Rust data.
        let code = unsafe {
            pxm_grant_record_signing_bytes_inference_egress_v1(
                id.as_ptr(),
                id.len(),
                SUBJECT_USER.as_ptr(),
                SUBJECT_USER.len(),
                DEVICE_X.as_ptr(),
                DEVICE_X.len(),
                NBF,
                EXP,
                true,
                500,
                false,
                provider_ptrs.as_ptr(),
                provider_lens.as_ptr(),
                any_hosts.as_ptr(),
                host_ptrs.as_ptr(),
                host_lens.as_ptr(),
                any_models.as_ptr(),
                model_counts.as_ptr(),
                scopes.len(),
                model_ptrs.as_ptr(),
                model_lens.as_ptr(),
                model_total_override.unwrap_or(flat_models.len()),
                classes.is_empty(),
                class_ptrs.as_ptr(),
                class_lens.as_ptr(),
                classes.len(),
                &mut out,
                &mut out_len,
            )
        };
        if code != PXM_OK {
            return Err(code);
        }
        Ok(take(out, out_len))
    }

    fn assemble_grant_record_via_abi(
        class: u32,
        signing_bytes: &[u8],
        sig: &[u8],
    ) -> Result<Vec<u8>, i32> {
        let mut out: *mut u8 = std::ptr::null_mut();
        let mut out_len: usize = 0;
        // SAFETY: live slices in, valid out-pointers.
        let code = unsafe {
            pxm_assemble_grant_record_v1(
                class,
                signing_bytes.as_ptr(),
                signing_bytes.len(),
                sig.as_ptr(),
                sig.len(),
                &mut out,
                &mut out_len,
            )
        };
        if code != PXM_OK {
            return Err(code);
        }
        Ok(take(out, out_len))
    }

    fn set_signing_bytes_via_abi(
        seq: u64,
        refresh: Option<u64>,
        record_bufs: &[Vec<u8>],
        root_pub: &[u8],
    ) -> Result<Vec<u8>, i32> {
        let record_ptrs: Vec<*const u8> = record_bufs.iter().map(|r| r.as_ptr()).collect();
        let record_lens: Vec<usize> = record_bufs.iter().map(Vec::len).collect();
        let mut out: *mut u8 = std::ptr::null_mut();
        let mut out_len: usize = 0;
        // SAFETY: arrays live for their counts; out-pointers valid.
        let code = unsafe {
            pxm_grant_set_signing_bytes_v1(
                seq,
                NOW,
                refresh.is_some(),
                refresh.unwrap_or(0),
                record_ptrs.as_ptr(),
                record_lens.as_ptr(),
                record_bufs.len(),
                root_pub.as_ptr(),
                root_pub.len(),
                &mut out,
                &mut out_len,
            )
        };
        if code != PXM_OK {
            return Err(code);
        }
        Ok(take(out, out_len))
    }

    #[test]
    fn grant_abi_bytes_match_the_crate_builders_exactly() {
        use proxenos_grants::{
            Binding, InferenceEgressBindingV1, ProviderScopeV1, SshAdmissionBindingV1,
            encode_binding,
        };

        // Marshaling adds NOTHING, per class: the ABI output is
        // byte-identical to a direct crate call over the same fields.
        let via_abi = admission_via_abi("adm-1", NBF, EXP, None, &[DEVICE_X], &["ssh"]).unwrap();
        let binding = Binding::SshAdmissionV1(SshAdmissionBindingV1 {
            dialer_device_uuids: vec![DEVICE_X.to_string()],
            target_services: vec!["ssh".to_string()],
        });
        let via_crate = grant_record_signing_bytes(
            GRANT_SSH_ADMISSION_PROFILE_V1,
            GrantRecordPayload {
                format_version: 0, // stamped by the crate
                grant_id: "adm-1".to_string(),
                subject_user: SUBJECT_USER.to_string(),
                seat_device_uuid: DEVICE_X.to_string(),
                class: GRANT_SSH_ADMISSION_PROFILE_V1.class(),
                binding: encode_binding(&binding).unwrap(),
                not_before_unix: NBF,
                expires_at_unix: EXP,
                use_count: None,
                human_in_loop: false,
            },
        )
        .unwrap();
        assert_eq!(via_abi, via_crate);
        assert!(via_abi.starts_with(GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1));

        // The egress shape, including the dynamic-pointer form (any_model +
        // classes) in scope 2 and the flattened model column split across
        // scopes.
        let via_abi = egress_via_abi(
            "egr-1",
            &[
                ("openai_compatible", Some("api.groq.com"), &["m1", "m2"]),
                ("anthropic", None, &[]),
            ],
            &["small"],
            None,
        )
        .unwrap();
        let binding = Binding::InferenceEgressV1(InferenceEgressBindingV1 {
            provider_scopes: vec![
                ProviderScopeV1 {
                    provider: "openai_compatible".to_string(),
                    any_endpoint_host: false,
                    endpoint_host: "api.groq.com".to_string(),
                    any_model: false,
                    models: vec!["m1".to_string(), "m2".to_string()],
                },
                ProviderScopeV1 {
                    provider: "anthropic".to_string(),
                    any_endpoint_host: true,
                    endpoint_host: String::new(),
                    any_model: true,
                    models: vec![],
                },
            ],
            any_request_class: false,
            request_classes: vec!["small".to_string()],
        });
        let via_crate = grant_record_signing_bytes(
            GRANT_INFERENCE_EGRESS_PROFILE_V1,
            GrantRecordPayload {
                format_version: 0,
                grant_id: "egr-1".to_string(),
                subject_user: SUBJECT_USER.to_string(),
                seat_device_uuid: DEVICE_X.to_string(),
                class: GRANT_INFERENCE_EGRESS_PROFILE_V1.class(),
                binding: encode_binding(&binding).unwrap(),
                not_before_unix: NBF,
                expires_at_unix: EXP,
                use_count: Some(500),
                human_in_loop: false,
            },
        )
        .unwrap();
        assert_eq!(via_abi, via_crate);
    }

    #[test]
    fn grant_abi_round_trip_verifies_under_the_production_verifier() {
        let signer = <SigningKey as p256::elliptic_curve::Generate>::generate();
        let root_pub = signer.verifying_key().to_sec1_bytes().to_vec();

        // One record per class, the exact path the phone drives: build →
        // sign raw → assemble → set → sign raw → assemble → verify.
        let sources = [
            (
                1u32,
                admission_via_abi("adm-mac", NBF, EXP, None, &[DEVICE_X], &["ssh"]).unwrap(),
            ),
            (2u32, signing_via_abi("sign-mac", &[GRANT_KEY_FP]).unwrap()),
            (
                3u32,
                egress_via_abi(
                    "egr-mac",
                    &[("anthropic", None, &[])],
                    &["small", "mid"],
                    None,
                )
                .unwrap(),
            ),
        ];
        let mut record_bufs = Vec::new();
        for (class, signing_bytes) in &sources {
            let sig: Signature = signer.sign(signing_bytes);
            record_bufs.push(
                assemble_grant_record_via_abi(*class, signing_bytes, &sig.to_bytes()).unwrap(),
            );
        }

        let set_signing =
            set_signing_bytes_via_abi(7, Some(3_600), &record_bufs, &root_pub).unwrap();
        assert!(set_signing.starts_with(GRANT_SET_DOMAIN_LABEL_V1));
        let sig: Signature = signer.sign(&set_signing);
        let mut out: *mut u8 = std::ptr::null_mut();
        let mut out_len: usize = 0;
        // SAFETY: live slices in, valid out-pointers.
        let code = unsafe {
            pxm_assemble_grant_set_v1(
                set_signing.as_ptr(),
                set_signing.len(),
                sig.to_bytes().as_ptr(),
                sig.to_bytes().len(),
                &mut out,
                &mut out_len,
            )
        };
        assert_eq!(code, PXM_OK);
        let set_buf = take(out, out_len);

        let set = GrantSet::decode(set_buf.as_slice()).unwrap();
        let verified = verify_grant_set(&set, &root_pub, DEVICE_X).unwrap();
        assert_eq!(verified.seq(), 7);
        assert_eq!(verified.refresh_interval_secs(), Some(3_600));
        assert!(verified.scope_device_uuid().is_none());
        let ids: Vec<&str> = verified.records().iter().map(|r| r.grant_id()).collect();
        assert_eq!(ids, ["adm-mac", "sign-mac", "egr-mac"]);
        assert_eq!(verified.records()[1].use_count(), Some(500));
        assert!(verified.records()[1].human_in_loop());
    }

    #[test]
    fn grant_error_codes_map_the_guards() {
        let signer = <SigningKey as p256::elliptic_curve::Generate>::generate();
        let root_pub = signer.verifying_key().to_sec1_bytes().to_vec();

        // Record-shape refusals, through the ABI. Each of these should be
        // unreachable from an imported v5 request (the phone's decode
        // refuses first); the crate re-enforces here regardless.
        assert_eq!(
            admission_via_abi("Bad_ID", NBF, EXP, None, &[DEVICE_X], &["ssh"]),
            Err(PXM_ERR_MALFORMED_GRANT)
        );
        assert_eq!(
            admission_via_abi("adm", NBF, EXP, Some(0), &[DEVICE_X], &["ssh"]),
            Err(PXM_ERR_ZERO_USE_COUNT)
        );
        assert_eq!(
            admission_via_abi(
                "adm",
                NBF,
                NBF + 366 * 24 * 3_600,
                None,
                &[DEVICE_X],
                &["ssh"]
            ),
            Err(PXM_ERR_VALIDITY_WINDOW_EXCEEDS_MAX)
        );

        // Binding refusals: an empty required dimension, an unknown
        // vocabulary value, a bad fingerprint grammar, an ambiguous
        // wildcard/set pair.
        assert_eq!(
            admission_via_abi("adm", NBF, EXP, None, &[], &["ssh"]),
            Err(PXM_ERR_INVALID_BINDING)
        );
        assert_eq!(
            admission_via_abi("adm", NBF, EXP, None, &[DEVICE_X], &["rdp"]),
            Err(PXM_ERR_INVALID_BINDING)
        );
        assert_eq!(
            signing_via_abi("sign", &["SHA256:short"]),
            Err(PXM_ERR_INVALID_BINDING)
        );
        // The AMBIGUOUS wildcard/set pair (any_model SET while a model is
        // present) — the test driver derives flags from emptiness so it
        // cannot express this; drive the raw entry point directly.
        {
            let id = "egr-ambiguous";
            let (provider_ptrs, provider_lens) = col(&["anthropic"]);
            let any_hosts = [1u8];
            let (host_ptrs, host_lens) = col(&[""]);
            let any_models = [1u8]; // the lie: any_model AND a model below
            let model_counts = [1usize];
            let (model_ptrs, model_lens) = col(&["m1"]);
            let mut out: *mut u8 = std::ptr::null_mut();
            let mut out_len: usize = 0;
            // SAFETY: every array/buffer below describes live Rust data.
            let code = unsafe {
                pxm_grant_record_signing_bytes_inference_egress_v1(
                    id.as_ptr(),
                    id.len(),
                    SUBJECT_USER.as_ptr(),
                    SUBJECT_USER.len(),
                    DEVICE_X.as_ptr(),
                    DEVICE_X.len(),
                    NBF,
                    EXP,
                    false,
                    0,
                    false,
                    provider_ptrs.as_ptr(),
                    provider_lens.as_ptr(),
                    any_hosts.as_ptr(),
                    host_ptrs.as_ptr(),
                    host_lens.as_ptr(),
                    any_models.as_ptr(),
                    model_counts.as_ptr(),
                    1,
                    model_ptrs.as_ptr(),
                    model_lens.as_ptr(),
                    1,
                    true,
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    &mut out,
                    &mut out_len,
                )
            };
            assert_eq!(code, PXM_ERR_INVALID_BINDING);
        }

        // The flattened-model column must be consumed exactly.
        assert_eq!(
            egress_via_abi(
                "egr",
                &[("anthropic", Some("api.anthropic.com"), &["m1", "m2"])],
                &[],
                Some(1)
            ),
            Err(PXM_ERR_INVALID_ARGUMENT)
        );
        // Counts are caller-controlled `size_t`s. Their sum must refuse on
        // overflow rather than panic across the extern-C boundary (or wrap
        // and reach an oversized slice in an optimized build).
        {
            let id = "egr-overflow";
            let (provider_ptrs, provider_lens) = col(&["anthropic", "openai_compatible"]);
            let any_hosts = [1u8, 1];
            let (host_ptrs, host_lens) = col(&["", ""]);
            let any_models = [1u8, 1];
            let model_counts = [usize::MAX, 1];
            let mut out: *mut u8 = std::ptr::null_mut();
            let mut out_len: usize = 0;
            // SAFETY: every non-empty array describes live Rust data; the
            // flattened model column is deliberately empty and valid at 0.
            let code = unsafe {
                pxm_grant_record_signing_bytes_inference_egress_v1(
                    id.as_ptr(),
                    id.len(),
                    SUBJECT_USER.as_ptr(),
                    SUBJECT_USER.len(),
                    DEVICE_X.as_ptr(),
                    DEVICE_X.len(),
                    NBF,
                    EXP,
                    false,
                    0,
                    false,
                    provider_ptrs.as_ptr(),
                    provider_lens.as_ptr(),
                    any_hosts.as_ptr(),
                    host_ptrs.as_ptr(),
                    host_lens.as_ptr(),
                    any_models.as_ptr(),
                    model_counts.as_ptr(),
                    2,
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    true,
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    &mut out,
                    &mut out_len,
                )
            };
            assert_eq!(code, PXM_ERR_INVALID_ARGUMENT);
            assert!(out.is_null());
            assert_eq!(out_len, 0);
        }

        // Set-level refusals.
        let record_bytes =
            admission_via_abi("adm-ok", NBF, EXP, None, &[DEVICE_X], &["ssh"]).unwrap();
        let sig: Signature = signer.sign(&record_bytes);
        let record_buf = assemble_grant_record_via_abi(1, &record_bytes, &sig.to_bytes()).unwrap();
        assert_eq!(
            set_signing_bytes_via_abi(0, None, std::slice::from_ref(&record_buf), &root_pub),
            Err(PXM_ERR_MALFORMED_GRANT)
        );
        assert_eq!(
            set_signing_bytes_via_abi(
                GRANT_SET_MAX_SEQ + 1,
                None,
                std::slice::from_ref(&record_buf),
                &root_pub
            ),
            Err(PXM_ERR_SEQ_OUT_OF_RANGE)
        );
        assert_eq!(
            set_signing_bytes_via_abi(1, Some(0), std::slice::from_ref(&record_buf), &root_pub),
            Err(PXM_ERR_ZERO_REFRESH_INTERVAL)
        );
        assert_eq!(
            set_signing_bytes_via_abi(
                1,
                None,
                &[record_buf.clone(), record_buf.clone()],
                &root_pub
            ),
            Err(PXM_ERR_DUPLICATE_GRANT_ID)
        );
        assert_eq!(
            set_signing_bytes_via_abi(1, None, &[vec![0xFF; 8]], &root_pub),
            Err(PXM_ERR_BAD_GRANT_RECORD_BYTES)
        );
        assert_eq!(
            set_signing_bytes_via_abi(1, None, std::slice::from_ref(&record_buf), b"not-a-key"),
            Err(PXM_ERR_BAD_ROOT_KEY)
        );

        // Assembler refusals: an unknown class refuses BY NAME before any
        // byte is read; cross-typed signing bytes refuse on the label.
        assert_eq!(
            assemble_grant_record_via_abi(99, &record_bytes, &sig.to_bytes()),
            Err(PXM_ERR_UNSUPPORTED_GRANT_PROFILE)
        );
        assert_eq!(
            assemble_grant_record_via_abi(2, &record_bytes, &sig.to_bytes()),
            Err(PXM_ERR_SIGNING_BYTES_LABEL)
        );
        let mut out: *mut u8 = std::ptr::null_mut();
        let mut out_len: usize = 0;
        // SAFETY: live slices in, valid out-pointers.
        let code = unsafe {
            pxm_assemble_grant_set_v1(
                record_bytes.as_ptr(),
                record_bytes.len(),
                sig.to_bytes().as_ptr(),
                sig.to_bytes().len(),
                &mut out,
                &mut out_len,
            )
        };
        assert_eq!(code, PXM_ERR_SIGNING_BYTES_LABEL);
    }
    /// Drive the relay-set entry point exactly as the Swift caller does.
    fn relay_set_via_abi(relays: &[(&str, &str, &str)]) -> (usize, String) {
        let name_ptrs: Vec<*const u8> = relays.iter().map(|r| r.0.as_ptr()).collect();
        let name_lens: Vec<usize> = relays.iter().map(|r| r.0.len()).collect();
        let url_ptrs: Vec<*const u8> = relays.iter().map(|r| r.1.as_ptr()).collect();
        let url_lens: Vec<usize> = relays.iter().map(|r| r.1.len()).collect();
        let region_ptrs: Vec<*const u8> = relays.iter().map(|r| r.2.as_ptr()).collect();
        let region_lens: Vec<usize> = relays.iter().map(|r| r.2.len()).collect();
        let mut position = usize::MAX;
        let mut out_ptr = std::ptr::null_mut();
        let mut out_len = 0usize;
        // SAFETY: every buffer outlives the call; out-params are valid.
        let code = unsafe {
            pxm_relay_set_input_error(
                name_ptrs.as_ptr(),
                name_lens.as_ptr(),
                url_ptrs.as_ptr(),
                url_lens.as_ptr(),
                region_ptrs.as_ptr(),
                region_lens.as_ptr(),
                relays.len(),
                &mut position,
                &mut out_ptr,
                &mut out_len,
            )
        };
        assert_eq!(code, PXM_OK);
        (position, String::from_utf8(take(out_ptr, out_len)).unwrap())
    }

    /// The export IS the crate's set rule: installed relays pass (position 0,
    /// an empty reason), and every refusal is the crate's first one, position
    /// and text, byte for byte.
    #[test]
    fn relay_set_export_is_the_crates_rule() {
        let installed = [
            ("fsn1", "https://fsn1.relay.proxenos.systems", "eu-fsn1"),
            ("hel1", "https://hel1.relay.proxenos.systems", "eu-hel1"),
            (
                "usw1-1",
                "https://usw1-1.relay.beta.proxenos.systems",
                "us-west",
            ),
        ];
        assert_eq!(relay_set_via_abi(&installed), (0, String::new()));
        assert_eq!(relay_set_via_abi(&[]), (0, String::new()));
        let hel1 = ("hel1", "https://hel1.relay.proxenos.systems", "");
        for refused in [
            ("fsn1", "https://fsn1.relay.pr\u{43e}xenos.systems", ""),
            ("fsn1", "https://fsn1.relay.prox\u{200b}enos.systems", ""),
            ("fsn1", "https://FSN1.relay.proxenos.systems", ""),
            ("fsn1", "https://ho\"st.example", ""),
            ("f\u{455}n1", "https://fsn1.relay.proxenos.systems", ""),
            (
                "fsn1",
                "https://fsn1.relay.proxenos.systems",
                "eu\u{2011}fsn1",
            ),
            ("", "https://fsn1.relay.proxenos.systems", ""),
            ("hel1", "https://fsn1.relay.proxenos.systems", ""),
            ("fsn1", "https://hel1.relay.proxenos.systems/", ""),
        ] {
            let set = [hel1, refused];
            let entries: Vec<RelayEntry> = set
                .iter()
                .map(|&(name, url, region)| RelayEntry {
                    name: name.into(),
                    url: url.into(),
                    roles: 0,
                    region: region.into(),
                })
                .collect();
            let want = relay_set_input_errors(&entries)
                .into_iter()
                .next()
                .expect("the crate refuses it");
            assert_eq!(want.0, 2, "{refused:?}");
            assert_eq!(relay_set_via_abi(&set), want, "{refused:?}");
        }
    }

    /// A string that is not UTF-8, or a NULL out-param, is an argument error,
    /// out-params untouched.
    #[test]
    fn relay_set_export_refuses_bad_arguments() {
        let bad = [0xffu8, 0xfe];
        let url = "https://fsn1.relay.proxenos.systems";
        let empty = "";
        let (name_ptrs, name_lens) = ([bad.as_ptr()], [bad.len()]);
        let (url_ptrs, url_lens) = ([url.as_ptr()], [url.len()]);
        let (region_ptrs, region_lens) = ([empty.as_ptr()], [0usize]);
        let mut position = 7usize;
        let mut out_ptr = std::ptr::null_mut();
        let mut out_len = 7usize;
        // SAFETY: every buffer outlives the call; out-params are valid.
        let code = unsafe {
            pxm_relay_set_input_error(
                name_ptrs.as_ptr(),
                name_lens.as_ptr(),
                url_ptrs.as_ptr(),
                url_lens.as_ptr(),
                region_ptrs.as_ptr(),
                region_lens.as_ptr(),
                1,
                &mut position,
                &mut out_ptr,
                &mut out_len,
            )
        };
        assert_eq!(code, PXM_ERR_INVALID_ARGUMENT);
        assert!(out_ptr.is_null());
        assert_eq!((position, out_len), (7, 7));
        let name = "fsn1";
        let (name_ptrs, name_lens) = ([name.as_ptr()], [name.len()]);
        // SAFETY: as above, with a NULL position out-param.
        let code = unsafe {
            pxm_relay_set_input_error(
                name_ptrs.as_ptr(),
                name_lens.as_ptr(),
                url_ptrs.as_ptr(),
                url_lens.as_ptr(),
                region_ptrs.as_ptr(),
                region_lens.as_ptr(),
                1,
                std::ptr::null_mut(),
                &mut out_ptr,
                &mut out_len,
            )
        };
        assert_eq!(code, PXM_ERR_INVALID_ARGUMENT);
        assert!(out_ptr.is_null());
        assert_eq!(out_len, 7);
    }

    /// Out-params that overlap, as a C caller can pass them, are an argument
    /// error with nothing written: each aliased pair, and one slot for all
    /// three. The set itself is refused, so a write would carry a position
    /// and a reason.
    #[test]
    fn relay_set_export_refuses_overlapping_out_params() {
        let (name, url, region) = ("fsn1", "https://FSN1.example", "");
        let (name_ptrs, name_lens) = ([name.as_ptr()], [name.len()]);
        let (url_ptrs, url_lens) = ([url.as_ptr()], [url.len()]);
        let (region_ptrs, region_lens) = ([region.as_ptr()], [0usize]);
        let call = |position: *mut usize, out_ptr: *mut *mut u8, out_len: *mut usize| {
            // SAFETY: every buffer outlives the call; out-params are valid
            // for writes (aliased on purpose).
            unsafe {
                pxm_relay_set_input_error(
                    name_ptrs.as_ptr(),
                    name_lens.as_ptr(),
                    url_ptrs.as_ptr(),
                    url_lens.as_ptr(),
                    region_ptrs.as_ptr(),
                    region_lens.as_ptr(),
                    1,
                    position,
                    out_ptr,
                    out_len,
                )
            }
        };
        let mut shared = 7usize;
        let mut other = 7usize;
        let mut out_ptr = std::ptr::null_mut::<u8>();
        let slot: *mut usize = &mut shared;
        let as_out_ptr = slot.cast::<*mut u8>();
        for (position, ptr, len) in [
            (slot, &raw mut out_ptr, slot),
            (slot, as_out_ptr, &raw mut other),
            (&raw mut other, as_out_ptr, slot),
            (slot, as_out_ptr, slot),
        ] {
            shared = 7;
            other = 7;
            assert_eq!(call(position, ptr, len), PXM_ERR_INVALID_ARGUMENT);
            assert!(out_ptr.is_null());
            assert_eq!((shared, other), (7, 7));
        }
    }
}
