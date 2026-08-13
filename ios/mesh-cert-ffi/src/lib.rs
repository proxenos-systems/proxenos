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
//! The hand-authored header (`include/proxenos_mesh_cert_ffi.h`) is the ABI
//! contract; keep both in lockstep.
#![deny(missing_docs)]

use prost::Message;
use proxenos_mesh_cert::{
    CertError, CertPayload, DeviceCert, ExternalKeyCustody, RelayEntry,
    assemble_cert_from_signing_bytes, assemble_snapshot_from_signing_bytes,
    external_cert_signing_bytes, external_snapshot_signing_bytes,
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
/// A relay entry failed the crate's mint-time validation (the canonical-form
/// rules: https, non-empty host, no trailing dot, no userinfo/query/fragment;
/// non-empty unique names; URL uniqueness after parse). byzantion/5.2.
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
        // Marshaling only: roles are force-stamped and every canonical-form
        // rule enforced by the crate; an empty region string = unspecified.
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
    /// is its own gate, never the main one, so the drift went unseen.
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
        let signer = SigningKey::random(&mut rand_core::OsRng);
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
        let signer = SigningKey::random(&mut rand_core::OsRng);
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
        let signer = SigningKey::random(&mut rand_core::OsRng);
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
}
