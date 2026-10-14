// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The gortyn/phase-7 C ABI the Mac helper links (decision 18, Q17): the ONE
//! attestation decode and its refusal predicate from `proxenos-piv-attestation`,
//! and the DER → low-S r‖s conversion from `p256`.
//!
//! **Marshaling only.** Every rule lives in a gate-covered crate; this layer
//! turns a C buffer into a crate call and the result into a fixed-size C
//! place. Nothing is allocated across the boundary, so the Swift side frees
//! nothing. The Swift wrapper calls these three functions from ONE file,
//! `macos/proxenos-approval/FactorFFI.swift`, which the macOS signing-files
//! check (P7-15, not yet landed) will byte-pin beside this crate.
//!
//! **Why a shim at all.** Swift parses no X.509 (decision 18): two parsers of
//! Yubico's private extensions would drift, so the Mac `enroll` reads the leaf
//! through the same function the daemon re-runs on every read. This crate is
//! its own workspace so its `unsafe` stays outside the main workspace's
//! allow-list, as `ios/mesh-cert-ffi`'s does.
//!
//! The header, `include/proxenos_factor_ffi.h`, is hand-authored; keep it in
//! lockstep with the items here.

use p256::ecdsa::Signature;
use proxenos_piv_attestation::{
    Attestation, AttestationError, Firmware, MAX_ATTESTATION_DER_BYTES, Refusal,
};

/// Success.
pub const PXF_OK: i32 = 0;
/// A required pointer was NULL.
pub const PXF_ERR_INVALID_ARGUMENT: i32 = 1;
/// [`AttestationError::TooLarge`].
pub const PXF_ERR_TOO_LARGE: i32 = 2;
/// [`AttestationError::Malformed`].
pub const PXF_ERR_MALFORMED: i32 = 3;
/// [`AttestationError::PolicyRefused`].
pub const PXF_ERR_POLICY_REFUSED: i32 = 4;
/// [`Refusal::FirmwareTooOld`].
pub const PXF_ERR_FIRMWARE_TOO_OLD: i32 = 5;
/// [`Refusal::WrongSlot`].
pub const PXF_ERR_WRONG_SLOT: i32 = 6;
/// Not one DER ECDSA P-256 signature.
pub const PXF_ERR_BAD_SIGNATURE: i32 = 7;

/// The longest DER ECDSA P-256 signature: a SEQUENCE of two 33-byte INTEGERs.
/// Anything longer is refused before it is read.
const MAX_SIGNATURE_DER_BYTES: usize = 72;

/// [`Attestation`] as a fixed C struct (`PxfAttestation` in the header).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PxfAttestation {
    pub public_key_sec1: [u8; 65],
    pub slot: u8,
    pub serial: u32,
    pub firmware_major: u8,
    pub firmware_minor: u8,
    pub firmware_patch: u8,
}

impl From<&Attestation> for PxfAttestation {
    fn from(a: &Attestation) -> Self {
        Self {
            public_key_sec1: a.public_key_sec1,
            slot: a.slot,
            serial: a.serial,
            firmware_major: a.firmware.major,
            firmware_minor: a.firmware.minor,
            firmware_patch: a.firmware.patch,
        }
    }
}

impl From<&PxfAttestation> for Attestation {
    fn from(a: &PxfAttestation) -> Self {
        Self {
            public_key_sec1: a.public_key_sec1,
            slot: a.slot,
            serial: a.serial,
            firmware: Firmware {
                major: a.firmware_major,
                minor: a.firmware_minor,
                patch: a.firmware_patch,
            },
        }
    }
}

/// Borrow a caller buffer of at most `cap` bytes. `None` (with the caller's
/// error) on a NULL pointer with `len > 0`; an over-cap length is the
/// caller's to refuse BEFORE this is called, so it is never read.
///
/// # Safety
///
/// When `len > 0`, `ptr` must be valid for `len` bytes for the duration of
/// the call (the header's buffer contract).
unsafe fn arg_slice<'a>(ptr: *const u8, len: usize) -> Option<&'a [u8]> {
    if len == 0 {
        return Some(&[]);
    }
    if ptr.is_null() {
        return None;
    }
    // SAFETY: non-NULL and valid for `len` bytes per this function's contract
    // (forwarded from the extern entry point's caller contract).
    Some(unsafe { std::slice::from_raw_parts(ptr, len) })
}

/// Decode an attestation LEAF (`proxenos_piv_attestation::decode`).
///
/// Returns [`PXF_OK`] and fills `*out`, or [`PXF_ERR_INVALID_ARGUMENT`],
/// [`PXF_ERR_TOO_LARGE`], [`PXF_ERR_MALFORMED`], [`PXF_ERR_POLICY_REFUSED`];
/// on an error `*out` is untouched.
///
/// # Safety
///
/// `der` must satisfy the header's buffer contract for `der_len` bytes, and
/// `out` must be NULL or valid for one `PxfAttestation` write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn proxenos_factor_attestation_decode(
    der: *const u8,
    der_len: usize,
    out: *mut PxfAttestation,
) -> i32 {
    if out.is_null() {
        return PXF_ERR_INVALID_ARGUMENT;
    }
    if der_len > MAX_ATTESTATION_DER_BYTES {
        return PXF_ERR_TOO_LARGE;
    }
    // SAFETY: the caller's buffer contract, forwarded.
    let Some(der) = (unsafe { arg_slice(der, der_len) }) else {
        return PXF_ERR_INVALID_ARGUMENT;
    };
    match proxenos_piv_attestation::decode(der) {
        Ok(attestation) => {
            // SAFETY: `out` is non-NULL (checked above) and valid for one
            // write per the caller contract.
            unsafe { out.write(PxfAttestation::from(&attestation)) };
            PXF_OK
        }
        Err(AttestationError::TooLarge) => PXF_ERR_TOO_LARGE,
        Err(AttestationError::Malformed(_)) => PXF_ERR_MALFORMED,
        Err(AttestationError::PolicyRefused { .. }) => PXF_ERR_POLICY_REFUSED,
    }
}

/// The ONE refusal predicate (`proxenos_piv_attestation::check`).
///
/// Returns [`PXF_OK`], [`PXF_ERR_INVALID_ARGUMENT`],
/// [`PXF_ERR_FIRMWARE_TOO_OLD`] or [`PXF_ERR_WRONG_SLOT`].
///
/// # Safety
///
/// `attestation` must be NULL or valid for one `PxfAttestation` read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn proxenos_factor_attestation_check(
    attestation: *const PxfAttestation,
) -> i32 {
    if attestation.is_null() {
        return PXF_ERR_INVALID_ARGUMENT;
    }
    // SAFETY: non-NULL (checked above) and valid for one read per the caller
    // contract; `PxfAttestation` is `Copy` with no invalid bit patterns.
    let attestation = unsafe { attestation.read() };
    match proxenos_piv_attestation::check(&Attestation::from(&attestation)) {
        Ok(()) => PXF_OK,
        Err(Refusal::FirmwareTooOld(_)) => PXF_ERR_FIRMWARE_TOO_OLD,
        Err(Refusal::WrongSlot(_)) => PXF_ERR_WRONG_SLOT,
    }
}

/// A DER ECDSA P-256 signature as the 64-byte r‖s proxd verifies, s in the
/// low half (gortyn/phase-7 decision 1; 7.0 G8 measured the token emitting a
/// high s about half the time, and proxd's verify accepting both).
///
/// Returns [`PXF_OK`] and fills `out`, or [`PXF_ERR_INVALID_ARGUMENT`] or
/// [`PXF_ERR_BAD_SIGNATURE`]; on an error `out` is untouched.
///
/// # Safety
///
/// `der` must satisfy the header's buffer contract for `der_len` bytes, and
/// `out` must be NULL or valid for 64 bytes of writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn proxenos_factor_signature_low_s(
    der: *const u8,
    der_len: usize,
    out: *mut u8,
) -> i32 {
    if out.is_null() {
        return PXF_ERR_INVALID_ARGUMENT;
    }
    if der_len > MAX_SIGNATURE_DER_BYTES {
        return PXF_ERR_BAD_SIGNATURE;
    }
    // SAFETY: the caller's buffer contract, forwarded.
    let Some(der) = (unsafe { arg_slice(der, der_len) }) else {
        return PXF_ERR_INVALID_ARGUMENT;
    };
    let Ok(signature) = Signature::from_der(der) else {
        return PXF_ERR_BAD_SIGNATURE;
    };
    let low = signature.normalize_s().unwrap_or(signature).to_bytes();
    // SAFETY: `out` is non-NULL (checked above) and valid for 64 bytes of
    // writes per the caller contract; `low` is exactly 64 bytes and cannot
    // overlap a caller buffer (it is this frame's own).
    unsafe { std::ptr::copy_nonoverlapping(low.as_ptr(), out, low.len()) };
    PXF_OK
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::VerifyingKey;
    use p256::ecdsa::signature::Verifier as _;

    /// gortyn/7.0's G5 vectors, the same file `proxenos-piv-attestation`'s
    /// tests read.
    const VECTORS: &str = include_str!(
        "../../../crates/proxenos-piv-attestation/tests/vectors/attestation-g5-v1.json"
    );

    /// Every value of `"<key>": "<hex>"` (or a bare number) in the vector file,
    /// in file order — enough of a reader for a fixed, committed file without
    /// a JSON dependency in this lock.
    fn field(key: &str) -> Vec<String> {
        let needle = format!("\"{key}\": ");
        VECTORS
            .match_indices(&needle)
            .map(|(at, _)| {
                let rest = &VECTORS[at + needle.len()..];
                let end = rest.find([',', '\n']).unwrap();
                rest[..end].trim_matches('"').to_owned()
            })
            .collect()
    }

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    fn decode(der: &[u8]) -> (i32, PxfAttestation) {
        let mut out = PxfAttestation {
            public_key_sec1: [0xee; 65],
            slot: 0xee,
            serial: 0xeeee_eeee,
            firmware_major: 0xee,
            firmware_minor: 0xee,
            firmware_patch: 0xee,
        };
        // SAFETY: a live slice and a live local.
        let rc = unsafe { proxenos_factor_attestation_decode(der.as_ptr(), der.len(), &mut out) };
        (rc, out)
    }

    fn low_s(der: &[u8]) -> (i32, [u8; 64]) {
        let mut out = [0xeeu8; 64];
        // SAFETY: a live slice and a live 64-byte local.
        let rc =
            unsafe { proxenos_factor_signature_low_s(der.as_ptr(), der.len(), out.as_mut_ptr()) };
        (rc, out)
    }

    #[test]
    fn decodes_both_g5_leaves_to_the_apdu_values() {
        let leaves = field("leaf_der_hex");
        let keys = field("public_key_sec1_hex");
        let serials = field("serial");
        let firmwares = field("firmware");
        assert_eq!(leaves.len(), 2, "the vector file holds both firmwares");
        for i in 0..leaves.len() {
            let (rc, a) = decode(&unhex(&leaves[i]));
            assert_eq!(rc, PXF_OK, "{}", firmwares[i]);
            assert_eq!(a.public_key_sec1.as_slice(), unhex(&keys[i]).as_slice());
            assert_eq!(a.slot, 0x9c);
            assert_eq!(a.serial.to_string(), serials[i]);
            let fw = format!(
                "{}.{}.{}",
                a.firmware_major, a.firmware_minor, a.firmware_patch
            );
            assert_eq!(fw, firmwares[i]);
            // SAFETY: a live local.
            assert_eq!(unsafe { proxenos_factor_attestation_check(&a) }, PXF_OK);
        }
    }

    #[test]
    fn refuses_the_issuer_and_garbage_and_leaves_out_untouched() {
        for der in [
            unhex(&field("issuer_der_hex")[0]),
            vec![],
            vec![0x30, 0x00],
            b"not der".to_vec(),
        ] {
            let (rc, out) = decode(&der);
            assert_eq!(rc, PXF_ERR_MALFORMED);
            assert_eq!(out.slot, 0xee, "out untouched on an error");
        }
        let (rc, _) = decode(&vec![0x30; MAX_ATTESTATION_DER_BYTES + 1]);
        assert_eq!(rc, PXF_ERR_TOO_LARGE);
    }

    #[test]
    fn refuses_a_spliced_policy() {
        // `.3.8` = 1.3.6.1.4.1.41482.3.8 as an extension: the OID, then an
        // OCTET STRING of the two policy bytes (PIN 03 always, touch 02
        // always). Touch 03 (cached) is the forged pair.
        let pattern = [
            0x06, 0x0a, 0x2b, 0x06, 0x01, 0x04, 0x01, 0x82, 0xc4, 0x0a, 0x03, 0x08, 0x04, 0x02,
            0x03, 0x02,
        ];
        let mut der = unhex(&field("leaf_der_hex")[1]);
        let at = der
            .windows(pattern.len())
            .position(|w| w == pattern)
            .expect("the .3.8 extension");
        der[at + pattern.len() - 1] = 0x03;
        assert_eq!(decode(&der).0, PXF_ERR_POLICY_REFUSED);
    }

    #[test]
    fn check_is_the_two_arm_predicate() {
        let (_, good) = decode(&unhex(&field("leaf_der_hex")[1]));
        let old = PxfAttestation {
            firmware_major: 5,
            firmware_minor: 2,
            firmware_patch: 9,
            ..good
        };
        let slot_9a = PxfAttestation { slot: 0x9a, ..good };
        let at_floor = PxfAttestation {
            firmware_major: 5,
            firmware_minor: 3,
            firmware_patch: 0,
            ..good
        };
        // SAFETY: live locals, and one NULL the function must refuse.
        unsafe {
            assert_eq!(
                proxenos_factor_attestation_check(&old),
                PXF_ERR_FIRMWARE_TOO_OLD
            );
            assert_eq!(
                proxenos_factor_attestation_check(&slot_9a),
                PXF_ERR_WRONG_SLOT
            );
            assert_eq!(proxenos_factor_attestation_check(&at_floor), PXF_OK);
            assert_eq!(
                proxenos_factor_attestation_check(std::ptr::null()),
                PXF_ERR_INVALID_ARGUMENT
            );
        }
    }

    #[test]
    fn null_pointers_are_refused() {
        let mut a = decode(&[]).1;
        let mut sig = [0u8; 64];
        // SAFETY: each call passes NULL where the contract allows the
        // function to refuse it, never to read it.
        unsafe {
            assert_eq!(
                proxenos_factor_attestation_decode(std::ptr::null(), 1, &mut a),
                PXF_ERR_INVALID_ARGUMENT
            );
            assert_eq!(
                proxenos_factor_attestation_decode([0u8].as_ptr(), 1, std::ptr::null_mut()),
                PXF_ERR_INVALID_ARGUMENT
            );
            assert_eq!(
                proxenos_factor_signature_low_s(std::ptr::null(), 1, sig.as_mut_ptr()),
                PXF_ERR_INVALID_ARGUMENT
            );
            assert_eq!(
                proxenos_factor_signature_low_s([0u8].as_ptr(), 1, std::ptr::null_mut()),
                PXF_ERR_INVALID_ARGUMENT
            );
        }
    }

    /// gortyn/7.0 G1's record run (head a1c449a3, docs/prds/gortyn/results/
    /// transcripts/M7.0-g1-vector.txt): the exact `ApprovalRequest::ssh_sign`
    /// bytes, 39070350's regenerated 9c key, the token's (low-S) DER and its
    /// high-S twin.
    const G1_REQUEST: &str = "70726f78656e6f732d617070726f76616c2d76310000000000000000087373682d7369676e000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f4ee6f8515170e090669387ae3f7fd9f109a47ba2be609bb7225ad7e5759d6ff3";
    const G1_PUBLIC_KEY: &str = "0433ce403c1e60c661e234ac8925785cd65b3a7a2df9abbbc2fa586314c5f6107af33c58b180a1685ed856a92466b8395d07113dee8cfd4ad49483522412214be2";
    const G1_DER: &str = "30450221009a99c24febac6fa4a9047422d4ddf37d7c719f60f75697909e60e9ed0b551635022048e9e5be86fca86e083719833d5ff91861a0650fc78f59d07f349ebca18cfaf5";
    const G1_LOW_RS: &str = "9a99c24febac6fa4a9047422d4ddf37d7c719f60f75697909e60e9ed0b55163548e9e5be86fca86e083719833d5ff91861a0650fc78f59d07f349ebca18cfaf5";
    const G1_HIGH_RS: &str = "9a99c24febac6fa4a9047422d4ddf37d7c719f60f75697909e60e9ed0b551635b7161a4079035792f7c8e67cc2a006e75b46959ddf8844b474852c065ad62a5c";
    /// The earlier G1 run (head dc858e30, the slot's FIRST key): the token's
    /// own signature there was HIGH-S, as recorded.
    const G1_EARLY_DER: &str = "3046022100a53c4e03f17d2d86a7c711045d4dba4adb06093be31a33909b843ceb915ac9af022100df6795cfbed9589728e6c856cbf5a2e100802da583c3ba5924bbf7a0f259382f";

    #[test]
    fn a_low_s_signature_passes_unchanged_and_verifies() {
        let (rc, rs) = low_s(&unhex(G1_DER));
        assert_eq!(rc, PXF_OK);
        assert_eq!(rs.as_slice(), unhex(G1_LOW_RS).as_slice());
        let key = VerifyingKey::from_sec1_bytes(&unhex(G1_PUBLIC_KEY)).unwrap();
        let sig = Signature::from_slice(&rs).unwrap();
        assert!(key.verify(&unhex(G1_REQUEST), &sig).is_ok());
    }

    #[test]
    fn a_high_s_signature_is_normalized_to_its_low_twin() {
        // G1's high-S twin, as the DER a token emits.
        let twin = Signature::from_slice(&unhex(G1_HIGH_RS)).unwrap().to_der();
        let (rc, rs) = low_s(twin.as_bytes());
        assert_eq!(rc, PXF_OK);
        assert_eq!(rs.as_slice(), unhex(G1_LOW_RS).as_slice());
    }

    #[test]
    fn the_recorded_high_s_token_signature_comes_out_low() {
        let early = Signature::from_der(&unhex(G1_EARLY_DER)).unwrap();
        assert!(
            early.normalize_s().is_some(),
            "the recorded signature is high-S"
        );
        let (rc, rs) = low_s(&unhex(G1_EARLY_DER));
        assert_eq!(rc, PXF_OK);
        assert_eq!(&rs[..32], &early.to_bytes()[..32], "r unchanged");
        assert_ne!(&rs[32..], &early.to_bytes()[32..], "s replaced");
        let out = Signature::from_slice(&rs).unwrap();
        assert!(out.normalize_s().is_none(), "the output is low-S");
    }

    #[test]
    fn refuses_what_is_not_one_der_signature() {
        let mut long = unhex(G1_DER);
        long.resize(MAX_SIGNATURE_DER_BYTES + 1, 0);
        for der in [vec![], b"not der".to_vec(), unhex(G1_LOW_RS), long] {
            let (rc, out) = low_s(&der);
            assert_eq!(rc, PXF_ERR_BAD_SIGNATURE);
            assert_eq!(out, [0xee; 64], "out untouched on an error");
        }
    }
}
