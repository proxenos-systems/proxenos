// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The byzantion/1.5 C-ABI shim over `proxenos-mesh-cert`'s external-signer
//! mint API — **marshaling only**: every stamp, guard, and verification
//! lives in the gate-covered crate; this layer converts C buffers to crate
//! calls and back for the platform enclave layers (Swift/SE now, Kotlin
//! later).
//!
//! Custody is closed **structurally** at the ABI: one entry point per
//! custody class ([`pxm_external_cert_payload_bytes_se`]), never a numeric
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
    CertError, CertPayload, DeviceCert, ExternalKeyCustody, assemble_cert, assemble_snapshot,
    external_cert_payload_bytes, external_snapshot_payload_bytes,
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

fn code_for(err: CertError) -> i32 {
    match err {
        CertError::BadRootKey => PXM_ERR_BAD_ROOT_KEY,
        CertError::UnifiedKeySlots => PXM_ERR_UNIFIED_KEY_SLOTS,
        // The payload builders can only return the two variants above today;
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
/// Same contract as [`pxm_external_cert_payload_bytes_se`].
#[allow(clippy::too_many_arguments)] // the C ABI mirrors CertPayload's field list
unsafe fn cert_payload_bytes_impl(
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
            // ABI when one does (it stays empty in every v1 flow).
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
        external_cert_payload_bytes(payload, custody, issuer).map_err(code_for)
    }
}

/// Build the canonical, ready-to-sign DeviceCert payload bytes with
/// **Secure-Enclave** custody (`proxenos-mesh-cert`'s
/// `external_cert_payload_bytes` under `ExternalKeyCustody::SecureEnclave`).
/// The crate — not the caller — stamps `format_version`,
/// `transport_key_kind`, `key_provenance` (`se`), and `issuer_key_sec1`,
/// and refuses the forbidden key-slot unification. The out-buffer is the
/// EXACT message to sign (P-256/ECDSA over SHA-256, 64-byte `r||s`);
/// reattach the signature with [`pxm_assemble_cert`].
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
pub unsafe extern "C" fn pxm_external_cert_payload_bytes_se(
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
        match cert_payload_bytes_impl(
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
/// Same contract as [`pxm_external_snapshot_payload_bytes`].
unsafe fn snapshot_payload_bytes_impl(
    epoch: u64,
    cert_ptrs: *const *const u8,
    cert_lens: *const usize,
    cert_count: usize,
    authority_pub_sec1: *const u8,
    authority_pub_sec1_len: usize,
) -> Result<Vec<u8>, i32> {
    // SAFETY: every raw access below forwards this function's caller
    // contract (the two arrays valid for cert_count elements; each cert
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
        let authority = arg_slice(authority_pub_sec1, authority_pub_sec1_len)?;
        // Revocation is deliberately absent from the ABI: an externally-
        // signed revocation list has no producer (the crate API's recorded
        // trigger — the first phone-driven revocation ceremony).
        external_snapshot_payload_bytes(epoch, &certs, None, authority).map_err(code_for)
    }
}

/// Build the canonical, ready-to-sign membership-snapshot payload bytes
/// (`proxenos-mesh-cert`'s `external_snapshot_payload_bytes`): epoch + the
/// given ENCODED DeviceCerts, no revocation. The crate stamps the snapshot
/// format version and the authority claim (`authority_pub_sec1`, the
/// external signer's own public key). The out-buffer is the exact message
/// to sign; reattach with [`pxm_assemble_snapshot`].
///
/// # Safety
///
/// `cert_ptrs`/`cert_lens` must be valid for `cert_count` elements (NULL
/// permitted when `cert_count == 0`), each `(cert_ptrs[i], cert_lens[i])` a
/// buffer per the header contract holding one encoded DeviceCert; the
/// remaining pointers as in [`pxm_external_cert_payload_bytes_se`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pxm_external_snapshot_payload_bytes(
    epoch: u64,
    cert_ptrs: *const *const u8,
    cert_lens: *const usize,
    cert_count: usize,
    authority_pub_sec1: *const u8,
    authority_pub_sec1_len: usize,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    // SAFETY: the entire caller contract is forwarded verbatim.
    unsafe {
        match snapshot_payload_bytes_impl(
            epoch,
            cert_ptrs,
            cert_lens,
            cert_count,
            authority_pub_sec1,
            authority_pub_sec1_len,
        ) {
            Ok(bytes) => write_out(bytes, out_ptr, out_len),
            Err(code) => code,
        }
    }
}

/// Assemble an ENCODED DeviceCert from the exact payload bytes
/// ([`pxm_external_cert_payload_bytes_se`]) and the platform's 64-byte
/// `r||s` signature over them. Pure marshaling over the crate's pure
/// constructor — deliberately NO validation here or there: `verify_cert`
/// (crate-side, on the consuming machine) is the one validator.
///
/// # Safety
///
/// Buffer and out-parameter contract as in
/// [`pxm_external_cert_payload_bytes_se`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pxm_assemble_cert(
    payload: *const u8,
    payload_len: usize,
    sig64: *const u8,
    sig64_len: usize,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    // SAFETY: forwarded caller contract on every buffer.
    unsafe {
        let payload = match arg_slice(payload, payload_len) {
            Ok(bytes) => bytes.to_vec(),
            Err(code) => return code,
        };
        let sig = match arg_slice(sig64, sig64_len) {
            Ok(bytes) => bytes.to_vec(),
            Err(code) => return code,
        };
        write_out(
            assemble_cert(payload, sig).encode_to_vec(),
            out_ptr,
            out_len,
        )
    }
}

/// Assemble an ENCODED SignedSnapshot from the exact payload bytes
/// ([`pxm_external_snapshot_payload_bytes`]) and the platform's 64-byte
/// `r||s` signature over them. Pure marshaling, like [`pxm_assemble_cert`]
/// — `AuthorizedSet::from_snapshot` is the validator.
///
/// # Safety
///
/// Buffer and out-parameter contract as in
/// [`pxm_external_cert_payload_bytes_se`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pxm_assemble_snapshot(
    payload: *const u8,
    payload_len: usize,
    sig64: *const u8,
    sig64_len: usize,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    // SAFETY: forwarded caller contract on every buffer.
    unsafe {
        let payload = match arg_slice(payload, payload_len) {
            Ok(bytes) => bytes.to_vec(),
            Err(code) => return code,
        };
        let sig = match arg_slice(sig64, sig64_len) {
            Ok(bytes) => bytes.to_vec(),
            Err(code) => return code,
        };
        write_out(
            assemble_snapshot(payload, sig).encode_to_vec(),
            out_ptr,
            out_len,
        )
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
        AuthorizedSet, KEY_PROVENANCE_SE, SignedSnapshot, VerifierPolicy, verify_cert,
    };

    const NOW: u64 = 1_800_000_000;

    /// Copy a shim out-buffer to a Vec and release it through the ABI.
    fn take(ptr: *mut u8, len: usize) -> Vec<u8> {
        // SAFETY: (ptr, len) came from a successful pxm_* out-parameter.
        let bytes = unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec();
        // SAFETY: released exactly once, right here.
        unsafe { pxm_buf_free(ptr, len) };
        bytes
    }

    /// Drive the cert entry point exactly as a C caller would.
    fn se_payload_via_abi(
        endpoint: &[u8],
        device: &str,
        capability: &[u8],
        issuer: &[u8],
    ) -> Result<Vec<u8>, i32> {
        let mut out: *mut u8 = std::ptr::null_mut();
        let mut out_len: usize = 0;
        // SAFETY: every (ptr, len) pair below describes a live Rust slice.
        let code = unsafe {
            pxm_external_cert_payload_bytes_se(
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

    fn assemble_via_abi(
        entry: unsafe extern "C" fn(
            *const u8,
            usize,
            *const u8,
            usize,
            *mut *mut u8,
            *mut usize,
        ) -> i32,
        payload: &[u8],
        sig: &[u8],
    ) -> Vec<u8> {
        let mut out: *mut u8 = std::ptr::null_mut();
        let mut out_len: usize = 0;
        // SAFETY: live slices in, valid out-pointers.
        let code = unsafe {
            entry(
                payload.as_ptr(),
                payload.len(),
                sig.as_ptr(),
                sig.len(),
                &mut out,
                &mut out_len,
            )
        };
        assert_eq!(code, PXM_OK);
        take(out, out_len)
    }

    #[test]
    fn abi_round_trip_verifies_under_production() {
        let signer = SigningKey::random(&mut rand_core::OsRng);
        let issuer = signer.verifying_key().to_sec1_bytes().to_vec();
        let a = [1u8; 32];
        let b = [2u8; 32];

        let mut cert_bufs = Vec::new();
        for (id, dev) in [(a, "device-a"), (b, "device-b")] {
            let payload = se_payload_via_abi(&id, dev, &[], &issuer).unwrap();
            let sig: Signature = signer.sign(&payload);
            cert_bufs.push(assemble_via_abi(
                pxm_assemble_cert,
                &payload,
                &sig.to_bytes(),
            ));
        }

        // Each assembled cert verifies under Production, provenance se.
        for buf in &cert_bufs {
            let cert = DeviceCert::decode(buf.as_slice()).unwrap();
            let payload = verify_cert(&cert, &issuer, NOW, VerifierPolicy::Production).unwrap();
            assert_eq!(payload.key_provenance, KEY_PROVENANCE_SE);
        }

        // Snapshot over the encoded certs, driven as a C caller would.
        let ptrs: Vec<*const u8> = cert_bufs.iter().map(|c| c.as_ptr()).collect();
        let lens: Vec<usize> = cert_bufs.iter().map(Vec::len).collect();
        let mut out: *mut u8 = std::ptr::null_mut();
        let mut out_len: usize = 0;
        // SAFETY: the two arrays are live for cert_count elements; every
        // element is a live buffer; out-pointers valid.
        let code = unsafe {
            pxm_external_snapshot_payload_bytes(
                1,
                ptrs.as_ptr(),
                lens.as_ptr(),
                cert_bufs.len(),
                issuer.as_ptr(),
                issuer.len(),
                &mut out,
                &mut out_len,
            )
        };
        assert_eq!(code, PXM_OK);
        let snap_payload = take(out, out_len);
        let sig: Signature = signer.sign(&snap_payload);
        let snap_buf = assemble_via_abi(pxm_assemble_snapshot, &snap_payload, &sig.to_bytes());

        let snapshot = SignedSnapshot::decode(snap_buf.as_slice()).unwrap();
        let set = AuthorizedSet::from_snapshot(&snapshot, &issuer, NOW, VerifierPolicy::Production)
            .unwrap();
        assert_eq!((set.len(), set.epoch()), (2, 1));
        assert!(set.contains(&a) && set.contains(&b));
    }

    #[test]
    fn abi_bytes_match_the_crate_builder_exactly() {
        // Marshaling adds NOTHING: the ABI output is byte-identical to a
        // direct crate call over the same fields.
        let signer = SigningKey::random(&mut rand_core::OsRng);
        let issuer = signer.verifying_key().to_sec1_bytes().to_vec();
        let via_abi = se_payload_via_abi(&[7u8; 32], "device-x", &[9u8; 32], &issuer).unwrap();
        let via_crate = external_cert_payload_bytes(
            CertPayload {
                endpoint_id: [7u8; 32].to_vec(),
                device_uuid: "device-x".to_string(),
                user_id: "operator".to_string(),
                role: "member".to_string(),
                chain_depth: 1,
                allowed_routes: vec![],
                not_after_unix: NOW + 3600,
                format_version: 0,
                capability_pubkey: [9u8; 32].to_vec(),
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
    }

    #[test]
    fn error_codes_map_the_guards() {
        let signer = SigningKey::random(&mut rand_core::OsRng);
        let issuer = signer.verifying_key().to_sec1_bytes().to_vec();
        let id = [5u8; 32];

        // The crate's fail-fast guards, through the ABI.
        assert_eq!(
            se_payload_via_abi(&id, "d5", &[], b"not-a-sec1-key"),
            Err(PXM_ERR_BAD_ROOT_KEY)
        );
        assert_eq!(
            se_payload_via_abi(&id, "d5", &id, &issuer),
            Err(PXM_ERR_UNIFIED_KEY_SLOTS)
        );

        // Marshaling-layer refusals: NULL required buffer, invalid UTF-8.
        let mut out: *mut u8 = std::ptr::null_mut();
        let mut out_len: usize = 0;
        // SAFETY: a deliberately-NULL endpoint with len > 0 must be REFUSED
        // before any read; every other buffer is live.
        let code = unsafe {
            pxm_external_cert_payload_bytes_se(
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
            pxm_external_cert_payload_bytes_se(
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
        // SAFETY: arrays and buffers live for one element; out-ptrs valid.
        let code = unsafe {
            pxm_external_snapshot_payload_bytes(
                1,
                ptrs.as_ptr(),
                lens.as_ptr(),
                1,
                issuer.as_ptr(),
                issuer.len(),
                &mut out,
                &mut out_len,
            )
        };
        assert_eq!(code, PXM_ERR_BAD_CERT_BYTES);
    }
}
