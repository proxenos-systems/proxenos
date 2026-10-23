// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The gortyn/phase-7 C ABI the Mac helper links (decision 18, Q17): the ONE
//! attestation decode and its refusal predicate from `proxenos-piv-attestation`,
//! the DER → low-S r‖s conversion from `p256`, the f9 issuer's shape check
//! from `x509-cert`, and the token's raw reads
//! from `proxenos-piv-card` (7.2b: D1, the operator's B-Rust ruling) — sign's
//! readiness, the PIN's retries, and `enroll`'s cross-check.
//!
//! **Marshaling only.** Every rule lives in a gate-covered crate; this layer
//! turns a C buffer into a crate call and the result into a fixed-size C
//! place. Nothing is allocated across the boundary, so the Swift side frees
//! nothing. The Swift wrapper calls these functions from ONE file,
//! `macos/proxenos-approval/FactorFFI.swift`, which the macOS signing-files
//! check (`macos/tools/assert-signing-files.sh`, P7-15) byte-pins beside this
//! crate.
//!
//! **The card reads** run through PCSC.framework (no entitlement: 7.0 G4),
//! SHARED and with no transaction, each call opening the card by its serial
//! and disconnecting it (`LeaveCard`) before it returns. The helper calls
//! them only BEFORE or AFTER CryptoTokenKit's signature, never during it: a
//! connect during the call blocks for the PIN dialog, and its first command
//! forces a second dialog (G4).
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
use proxenos_piv_card::apdu::SEC1_P256_LEN;
use proxenos_piv_card::card::pcsc_cards::PcscCards;
use proxenos_piv_card::card::{self, CardError, Cards, OpenFailure};
use proxenos_piv_card::cross_check::{self, Disagreement, SlotRefusal};
use proxenos_piv_card::readiness::{self, NotReady};
use x509_cert::Certificate;
use x509_cert::der::Decode as _;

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
/// [`NotReady::Unavailable`], [`OpenFailure::Unavailable`]: the smart-card
/// service cannot be reached.
pub const PXF_ERR_SMARTCARD_UNAVAILABLE: i32 = 8;
/// [`NotReady::Absent`]: no reader answers the serial.
pub const PXF_ERR_TOKEN_ABSENT: i32 = 9;
/// [`NotReady::Busy`]: held by another client, or reset under us.
pub const PXF_ERR_TOKEN_BUSY: i32 = 10;
/// [`NotReady::KeyInvalidated`]: slot 9c no longer holds the enrolled key, or
/// holds it off enroll's rules (not generated on the token, or not PIN and
/// touch ALWAYS).
pub const PXF_ERR_KEY_INVALIDATED: i32 = 11;
/// [`NotReady::PinBlocked`].
pub const PXF_ERR_PIN_BLOCKED: i32 = 12;
/// [`NotReady::Unexpected`]: an answer PIV would not give, or a card fault.
pub const PXF_ERR_CARD: i32 = 13;
/// [`SlotRefusal::NoMetadata`].
pub const PXF_ERR_NO_METADATA: i32 = 14;
/// [`SlotRefusal::NotP256`].
pub const PXF_ERR_NOT_P256: i32 = 15;
/// [`SlotRefusal::Imported`].
pub const PXF_ERR_IMPORTED: i32 = 16;
/// [`SlotRefusal::PolicyNotAlways`].
pub const PXF_ERR_POLICY_NOT_ALWAYS: i32 = 17;
/// [`Disagreement::Key`].
pub const PXF_ERR_KEY_MISMATCH: i32 = 18;
/// [`Disagreement::Serial`].
pub const PXF_ERR_SERIAL_MISMATCH: i32 = 19;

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
/// `out` must be NULL or valid for one `PxfAttestation` write, and aligned
/// for `PxfAttestation` (`ptr::write` requires it; a C or Swift
/// `PxfAttestation` value always is).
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
            // SAFETY: `out` is non-NULL (checked above), and valid and aligned
            // for one write per the caller contract.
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
/// `attestation` must be NULL or valid for one `PxfAttestation` read, and
/// aligned for `PxfAttestation` (`ptr::read` requires it; a C or Swift
/// `PxfAttestation` value always is).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn proxenos_factor_attestation_check(
    attestation: *const PxfAttestation,
) -> i32 {
    if attestation.is_null() {
        return PXF_ERR_INVALID_ARGUMENT;
    }
    // SAFETY: non-NULL (checked above), and valid and aligned for one read
    // per the caller contract; `PxfAttestation` is `Copy` with no invalid bit
    // patterns.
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

/// Whether `der` is ONE DER X.509 certificate (`x509_cert::Certificate`,
/// strict DER, nothing after it): what `enroll` requires of the f9 issuer
/// before storing it as given (7.2b). ykman writes PEM unless told `-F der`,
/// and the issuer is otherwise never parsed until chain verification lands
/// (`docs/future/0242`), so a PEM file was stored unchecked. Only the shape:
/// no field is read and nothing is verified.
///
/// Returns [`PXF_OK`], [`PXF_ERR_INVALID_ARGUMENT`], [`PXF_ERR_TOO_LARGE`] or
/// [`PXF_ERR_MALFORMED`].
///
/// # Safety
///
/// `der` must satisfy the header's buffer contract for `der_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn proxenos_factor_certificate_check(der: *const u8, der_len: usize) -> i32 {
    if der_len > MAX_ATTESTATION_DER_BYTES {
        return PXF_ERR_TOO_LARGE;
    }
    // SAFETY: the caller's buffer contract, forwarded.
    let Some(der) = (unsafe { arg_slice(der, der_len) }) else {
        return PXF_ERR_INVALID_ARGUMENT;
    };
    match Certificate::from_der(der) {
        Ok(_) => PXF_OK,
        Err(_) => PXF_ERR_MALFORMED,
    }
}

/// Sign's readiness on the card (`proxenos_piv_card::readiness::open_ready`):
/// the token with `serial` answers, its slot 9c holds `enrolled_key` (65
/// bytes, uncompressed SEC1) generated on the token with PIN ALWAYS + touch
/// ALWAYS (enroll's rules, re-read at every sign: the gortyn/phase-7 code
/// security review's S2), and its PIN has retries left.
///
/// Returns [`PXF_OK`], [`PXF_ERR_INVALID_ARGUMENT`],
/// [`PXF_ERR_SMARTCARD_UNAVAILABLE`], [`PXF_ERR_TOKEN_ABSENT`],
/// [`PXF_ERR_TOKEN_BUSY`], [`PXF_ERR_KEY_INVALIDATED`],
/// [`PXF_ERR_PIN_BLOCKED`] or [`PXF_ERR_CARD`].
///
/// # Safety
///
/// `enrolled_key` must be NULL or valid for 65 bytes of reads.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn proxenos_factor_card_ready(serial: u32, enrolled_key: *const u8) -> i32 {
    // SAFETY: the caller's contract, forwarded (65 bytes or NULL).
    let Some(key) = (unsafe { arg_slice(enrolled_key, SEC1_P256_LEN) }) else {
        return PXF_ERR_INVALID_ARGUMENT;
    };
    let key: &[u8; SEC1_P256_LEN] = key.try_into().expect("arg_slice returned 65 bytes");
    card_ready(PcscCards::establish, serial, key)
}

/// The PIN's retries left on the token with `serial`
/// (`proxenos_piv_card::readiness::pin_retries`, after a fresh SELECT): the
/// read the helper makes after CryptoTokenKit's −5, never during the call
/// (#644's review, F2), and before `enroll`'s PIN.
///
/// Returns [`PXF_OK`] and fills `*remaining`, or [`PXF_ERR_INVALID_ARGUMENT`],
/// [`PXF_ERR_SMARTCARD_UNAVAILABLE`], [`PXF_ERR_TOKEN_ABSENT`],
/// [`PXF_ERR_TOKEN_BUSY`] or [`PXF_ERR_CARD`]; on an error `*remaining` is
/// untouched.
///
/// # Safety
///
/// `remaining` must be NULL or valid for one `u8` write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn proxenos_factor_card_pin_retries(serial: u32, remaining: *mut u8) -> i32 {
    if remaining.is_null() {
        return PXF_ERR_INVALID_ARGUMENT;
    }
    match card_pin_retries(PcscCards::establish, serial) {
        Ok(left) => {
            // SAFETY: non-NULL (checked above) and valid for one write per
            // the caller contract.
            unsafe { remaining.write(left) };
            PXF_OK
        }
        Err(code) => code,
    }
}

/// `enroll`'s cross-check (decision 18's caller 2, through
/// `proxenos_piv_card::cross_check`): the token with `serial` holds in slot
/// 9c a P-256 key generated on it, PIN ALWAYS + touch ALWAYS, equal to the
/// attested key, and answers GET SERIAL with `serial`, the attested serial.
///
/// Returns [`PXF_OK`], [`PXF_ERR_INVALID_ARGUMENT`],
/// [`PXF_ERR_SMARTCARD_UNAVAILABLE`], [`PXF_ERR_TOKEN_ABSENT`],
/// [`PXF_ERR_TOKEN_BUSY`], [`PXF_ERR_NO_METADATA`], [`PXF_ERR_NOT_P256`],
/// [`PXF_ERR_IMPORTED`], [`PXF_ERR_POLICY_NOT_ALWAYS`],
/// [`PXF_ERR_KEY_MISMATCH`], [`PXF_ERR_SERIAL_MISMATCH`] or [`PXF_ERR_CARD`].
///
/// # Safety
///
/// `attestation` must be NULL or valid for one `PxfAttestation` read, and
/// aligned for `PxfAttestation` (`ptr::read` requires it; a C or Swift
/// `PxfAttestation` value always is).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn proxenos_factor_card_cross_check(
    serial: u32,
    attestation: *const PxfAttestation,
) -> i32 {
    if attestation.is_null() {
        return PXF_ERR_INVALID_ARGUMENT;
    }
    // SAFETY: non-NULL (checked above), and valid and aligned for one read
    // per the caller contract; `PxfAttestation` is `Copy` with no invalid bit
    // patterns.
    let attestation = Attestation::from(&unsafe { attestation.read() });
    card_cross_check(PcscCards::establish, serial, &attestation)
}

fn card_ready<C: Cards>(
    establish: impl FnOnce() -> Result<C, CardError>,
    serial: u32,
    enrolled_key: &[u8; SEC1_P256_LEN],
) -> i32 {
    let Ok(mut cards) = establish() else {
        return PXF_ERR_SMARTCARD_UNAVAILABLE;
    };
    // The card is dropped here — disconnected `LeaveCard` — before the
    // helper's CryptoTokenKit call.
    match readiness::open_ready(&mut cards, serial, enrolled_key) {
        Ok(_card) => PXF_OK,
        Err(verdict) => not_ready(verdict),
    }
}

fn card_pin_retries<C: Cards>(
    establish: impl FnOnce() -> Result<C, CardError>,
    serial: u32,
) -> Result<u8, i32> {
    let mut cards = establish().map_err(|_| PXF_ERR_SMARTCARD_UNAVAILABLE)?;
    let mut card = card::open_pinned(&mut cards, serial).map_err(not_open)?;
    // A fresh SELECT: CryptoTokenKit's own session may have left the token
    // in another state since the serial was read.
    readiness::select(&mut card).map_err(fault)?;
    readiness::pin_retries(&mut card)
        .map_err(fault)?
        .ok_or(PXF_ERR_CARD)
}

fn card_cross_check<C: Cards>(
    establish: impl FnOnce() -> Result<C, CardError>,
    serial: u32,
    attestation: &Attestation,
) -> i32 {
    let Ok(mut cards) = establish() else {
        return PXF_ERR_SMARTCARD_UNAVAILABLE;
    };
    let mut card = match card::open_pinned(&mut cards, serial) {
        Ok(card) => card,
        Err(e) => return not_open(e),
    };
    let metadata = match cross_check::slot_metadata(&mut card) {
        Ok(metadata) => metadata,
        Err(SlotRefusal::Card(e)) => return fault(e),
        Err(SlotRefusal::NoMetadata) => return PXF_ERR_NO_METADATA,
        Err(SlotRefusal::NotP256) => return PXF_ERR_NOT_P256,
        Err(SlotRefusal::Imported) => return PXF_ERR_IMPORTED,
        Err(SlotRefusal::PolicyNotAlways { .. }) => return PXF_ERR_POLICY_NOT_ALWAYS,
    };
    match cross_check::token_is_attested(&mut card, attestation, &metadata, serial) {
        Ok(()) => PXF_OK,
        Err(Disagreement::Card(e)) => fault(e),
        Err(Disagreement::NoSerial) => PXF_ERR_CARD,
        Err(Disagreement::Key) => PXF_ERR_KEY_MISMATCH,
        Err(Disagreement::Serial) => PXF_ERR_SERIAL_MISMATCH,
    }
}

fn not_ready(verdict: NotReady) -> i32 {
    match verdict {
        NotReady::Unavailable => PXF_ERR_SMARTCARD_UNAVAILABLE,
        NotReady::Absent => PXF_ERR_TOKEN_ABSENT,
        NotReady::Busy => PXF_ERR_TOKEN_BUSY,
        NotReady::KeyInvalidated => PXF_ERR_KEY_INVALIDATED,
        NotReady::PinBlocked => PXF_ERR_PIN_BLOCKED,
        NotReady::Unexpected => PXF_ERR_CARD,
    }
}

fn not_open(e: OpenFailure) -> i32 {
    match e {
        OpenFailure::Unavailable => PXF_ERR_SMARTCARD_UNAVAILABLE,
        OpenFailure::Absent => PXF_ERR_TOKEN_ABSENT,
        OpenFailure::Busy => PXF_ERR_TOKEN_BUSY,
    }
}

/// A card fault, as readiness reads it (`readiness::fault`).
fn fault(e: CardError) -> i32 {
    not_ready(readiness::fault(e))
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

    // The card reads, against a scripted card: the 7.0 recordings of
    // 39070350 after its 9c regeneration (crates/proxenos-piv-card/tests/
    // vectors/recorded-7.0.json, by name), and each verdict's own answer.
    // The rules are proxenos-piv-card's, tested there and through the Linux
    // helper; these pin what each call sends and the code it returns.

    use std::collections::VecDeque;
    use std::ffi::{CStr, CString};

    use proxenos_piv_card::apdu;

    const SERIAL: u32 = 39_070_350;
    /// `select_piv`.
    const SELECTED: &str = "61114f0600001000010079074f05a0000003089000";
    /// `get_serial_regenerated`: 39070350.
    const SERIAL_ANSWER: &str = "02542a8e9000";
    /// `get_metadata_9c_regenerated`: the G1 key, generated, ALWAYS/ALWAYS.
    const KEY_9C: &str = "01011102020302030101044386410433ce403c1e60c661e234ac8925785cd65b3a7a2df9abbbc2fa586314c5f6107af33c58b180a1685ed856a92466b8395d07113dee8cfd4ad49483522412214be29000";
    /// `get_metadata_9c_imported`: another key, imported.
    const KEY_9C_IMPORTED: &str = "0101110202030203010204438641048fdd7a352d5d301763d8d5635fa44862a5e8d3ee12867ce1ff3858b9e987e192ac1c9855933dd99619bfb4e49d156ddc4ef02821da3936292f881115a591bab49000";
    /// `get_metadata_80_3_of_3`.
    const PIN_3_OF_3: &str = "0101ff050101060203039000";
    /// The same with no retries left (tag 06 = 03 00).
    const PIN_0_OF_3: &str = "0101ff050101060203009000";

    type Step = (Vec<u8>, Result<Vec<u8>, CardError>);

    fn step(cmd: &[u8], resp: &str) -> Step {
        (cmd.to_vec(), Ok(unhex(resp)))
    }

    /// A card that answers its script in order, checks each command, and
    /// never begins a transaction: the Mac's reads are transaction-free.
    struct Script(VecDeque<Step>);

    impl card::Transmit for Script {
        fn transmit(&mut self, apdu: &[u8]) -> Result<Vec<u8>, CardError> {
            let (cmd, resp) = self
                .0
                .pop_front()
                .unwrap_or_else(|| panic!("unscripted command {apdu:02x?}"));
            assert_eq!(apdu, cmd.as_slice());
            resp
        }
    }

    impl card::Card for Script {
        fn transaction<R>(
            &mut self,
            _: impl FnOnce(&mut dyn card::Transmit) -> R,
        ) -> Result<R, CardError> {
            panic!("the Mac's reads begin no transaction")
        }

        fn reconnect(&mut self) -> Result<(), CardError> {
            panic!("the Mac's reads never reconnect")
        }
    }

    impl Drop for Script {
        fn drop(&mut self) {
            if !std::thread::panicking() {
                assert!(self.0.is_empty(), "unsent steps: {:?}", self.0);
            }
        }
    }

    /// The service: one Yubico reader holding a scripted card (or failing
    /// its connect), or no reader at all.
    struct Service(Option<Result<Script, CardError>>);

    impl Cards for Service {
        type Card = Script;

        fn readers(&mut self) -> Result<Vec<CString>, CardError> {
            Ok(self
                .0
                .iter()
                .map(|_| c"Yubico YubiKey OTP+FIDO+CCID".to_owned())
                .collect())
        }

        fn connect(&mut self, _: &CStr) -> Result<Script, CardError> {
            self.0.take().expect("connected once")
        }
    }

    fn service(steps: Vec<Step>) -> impl FnOnce() -> Result<Service, CardError> {
        move || Ok(Service(Some(Ok(Script(steps.into())))))
    }

    /// SELECT + GET SERIAL: what `open_pinned` sends a Yubico reader.
    fn opened() -> Vec<Step> {
        vec![
            step(&apdu::select(), SELECTED),
            step(&apdu::get_serial(), SERIAL_ANSWER),
        ]
    }

    /// One readiness pass after the open: SELECT, the key, then the PIN.
    fn pass(key: &str, pin: Option<&str>) -> Vec<Step> {
        let mut steps = vec![
            step(&apdu::select(), SELECTED),
            step(&apdu::get_metadata(apdu::SLOT_9C), key),
        ];
        steps.extend(pin.map(|pin| step(&apdu::get_metadata(apdu::SLOT_PIN), pin)));
        steps
    }

    fn enrolled() -> [u8; 65] {
        unhex(G1_PUBLIC_KEY).try_into().unwrap()
    }

    #[test]
    fn readiness_opens_by_serial_then_reads_the_key_and_the_pin() {
        let steps = [opened(), pass(KEY_9C, Some(PIN_3_OF_3))].concat();
        assert_eq!(card_ready(service(steps), SERIAL, &enrolled()), PXF_OK);
    }

    #[test]
    fn each_readiness_failure_is_its_code() {
        let twice =
            |key: &str, pin: Option<&str>| [opened(), pass(key, pin), pass(key, pin)].concat();
        let cases: [(&str, Vec<Step>, i32); 5] = [
            (
                "an empty slot",
                twice("6a88", None),
                PXF_ERR_KEY_INVALIDATED,
            ),
            (
                "another key",
                twice(KEY_9C_IMPORTED, None),
                PXF_ERR_KEY_INVALIDATED,
            ),
            (
                "no retries",
                twice(KEY_9C, Some(PIN_0_OF_3)),
                PXF_ERR_PIN_BLOCKED,
            ),
            (
                "not a PIN counter",
                twice(KEY_9C, Some("6d00")),
                PXF_ERR_CARD,
            ),
            (
                "another serial",
                vec![
                    step(&apdu::select(), SELECTED),
                    step(&apdu::get_serial(), "02542a8f9000"),
                ],
                PXF_ERR_TOKEN_ABSENT,
            ),
        ];
        for (name, steps, code) in cases {
            assert_eq!(
                card_ready(service(steps), SERIAL, &enrolled()),
                code,
                "{name}"
            );
        }
        let no_service = || Err::<Service, _>(CardError::Unavailable);
        assert_eq!(
            card_ready(no_service, SERIAL, &enrolled()),
            PXF_ERR_SMARTCARD_UNAVAILABLE
        );
        let no_reader = || Ok(Service(None));
        assert_eq!(
            card_ready(no_reader, SERIAL, &enrolled()),
            PXF_ERR_TOKEN_ABSENT
        );
        let held = || Ok(Service(Some(Err(CardError::Busy))));
        assert_eq!(card_ready(held, SERIAL, &enrolled()), PXF_ERR_TOKEN_BUSY);
    }

    #[test]
    fn pin_retries_is_a_fresh_select_then_the_counter() {
        let read = |pin: &str| {
            let mut steps = opened();
            steps.push(step(&apdu::select(), SELECTED));
            steps.push(step(&apdu::get_metadata(apdu::SLOT_PIN), pin));
            card_pin_retries(service(steps), SERIAL)
        };
        assert_eq!(read(PIN_3_OF_3), Ok(3));
        assert_eq!(read(PIN_0_OF_3), Ok(0));
        assert_eq!(read("6d00"), Err(PXF_ERR_CARD));
        let no_reader = || Ok(Service(None));
        assert_eq!(
            card_pin_retries(no_reader, SERIAL),
            Err(PXF_ERR_TOKEN_ABSENT)
        );
        // SAFETY: NULL, which the function refuses before any read.
        assert_eq!(
            unsafe { proxenos_factor_card_pin_retries(SERIAL, std::ptr::null_mut()) },
            PXF_ERR_INVALID_ARGUMENT
        );
    }

    #[test]
    fn the_cross_check_holds_the_token_to_its_attestation() {
        // The G5 leaf of 39070350 attests the regenerated key.
        let (rc, leaf) = decode(&unhex(&field("leaf_der_hex")[0]));
        assert_eq!(rc, PXF_OK);
        let attested = Attestation::from(&leaf);
        let check = |key: &str, serial: &str| {
            let mut steps = opened();
            steps.push(step(&apdu::get_metadata(apdu::SLOT_9C), key));
            if key == KEY_9C {
                steps.push(step(&apdu::get_serial(), serial));
            }
            card_cross_check(service(steps), SERIAL, &attested)
        };
        assert_eq!(check(KEY_9C, SERIAL_ANSWER), PXF_OK);
        assert_eq!(check(KEY_9C, "02542a8f9000"), PXF_ERR_SERIAL_MISMATCH);
        assert_eq!(check(KEY_9C, "6d00"), PXF_ERR_CARD);
        assert_eq!(check(KEY_9C_IMPORTED, ""), PXF_ERR_IMPORTED);
        assert_eq!(check("6a88", ""), PXF_ERR_NO_METADATA);
        let cached = KEY_9C.replacen("02020302", "02020303", 1);
        assert_eq!(check(&cached, ""), PXF_ERR_POLICY_NOT_ALWAYS);
        let other = Attestation {
            public_key_sec1: [0x04; 65],
            ..attested.clone()
        };
        let mut steps = opened();
        steps.push(step(&apdu::get_metadata(apdu::SLOT_9C), KEY_9C));
        assert_eq!(
            card_cross_check(service(steps), SERIAL, &other),
            PXF_ERR_KEY_MISMATCH
        );
        // SAFETY: NULL, which the function refuses before any read.
        assert_eq!(
            unsafe { proxenos_factor_card_cross_check(SERIAL, std::ptr::null()) },
            PXF_ERR_INVALID_ARGUMENT
        );
        // SAFETY: NULL, which the function refuses before any read.
        assert_eq!(
            unsafe { proxenos_factor_card_ready(SERIAL, std::ptr::null()) },
            PXF_ERR_INVALID_ARGUMENT
        );
    }

    #[test]
    fn the_issuer_check_admits_one_der_certificate_only() {
        let check = |der: &[u8]| {
            // SAFETY: a live slice.
            unsafe { proxenos_factor_certificate_check(der.as_ptr(), der.len()) }
        };
        let issuers = field("issuer_der_hex");
        assert_eq!(issuers.len(), 2, "both G5 issuers");
        for issuer in &issuers {
            assert_eq!(check(&unhex(issuer)), PXF_OK);
        }
        let issuer = unhex(&issuers[0]);
        // ykman's default, PEM: the base64 armor of the same certificate.
        let pem = b"-----BEGIN CERTIFICATE-----\nMIIC...\n-----END CERTIFICATE-----\n";
        let mut trailing = issuer.clone();
        trailing.push(0);
        let two = [issuer.clone(), issuer.clone()].concat();
        for (name, der) in [
            ("PEM", pem.to_vec()),
            ("a trailing byte", trailing),
            ("two certificates", two),
            ("a truncated one", issuer[..issuer.len() - 1].to_vec()),
            ("empty", vec![]),
        ] {
            assert_eq!(check(&der), PXF_ERR_MALFORMED, "{name}");
        }
        assert_eq!(
            check(&vec![0x30; MAX_ATTESTATION_DER_BYTES + 1]),
            PXF_ERR_TOO_LARGE
        );
        // SAFETY: NULL with a length, which the function refuses unread.
        assert_eq!(
            unsafe { proxenos_factor_certificate_check(std::ptr::null(), 1) },
            PXF_ERR_INVALID_ARGUMENT
        );
    }

    /// The hand-authored header's codes are these: every `#define PXF_*` in
    /// include/proxenos_factor_ffi.h, by name and value, and no other.
    #[test]
    fn the_header_states_every_code() {
        let header = include_str!("../include/proxenos_factor_ffi.h");
        let stated: Vec<(&str, i32)> = header
            .lines()
            .filter_map(|line| {
                let mut words = line.strip_prefix("#define PXF_")?.split_whitespace();
                Some((words.next()?, words.next()?.parse().ok()?))
            })
            .collect();
        let codes = [
            ("OK", PXF_OK),
            ("ERR_INVALID_ARGUMENT", PXF_ERR_INVALID_ARGUMENT),
            ("ERR_TOO_LARGE", PXF_ERR_TOO_LARGE),
            ("ERR_MALFORMED", PXF_ERR_MALFORMED),
            ("ERR_POLICY_REFUSED", PXF_ERR_POLICY_REFUSED),
            ("ERR_FIRMWARE_TOO_OLD", PXF_ERR_FIRMWARE_TOO_OLD),
            ("ERR_WRONG_SLOT", PXF_ERR_WRONG_SLOT),
            ("ERR_BAD_SIGNATURE", PXF_ERR_BAD_SIGNATURE),
            ("ERR_SMARTCARD_UNAVAILABLE", PXF_ERR_SMARTCARD_UNAVAILABLE),
            ("ERR_TOKEN_ABSENT", PXF_ERR_TOKEN_ABSENT),
            ("ERR_TOKEN_BUSY", PXF_ERR_TOKEN_BUSY),
            ("ERR_KEY_INVALIDATED", PXF_ERR_KEY_INVALIDATED),
            ("ERR_PIN_BLOCKED", PXF_ERR_PIN_BLOCKED),
            ("ERR_CARD", PXF_ERR_CARD),
            ("ERR_NO_METADATA", PXF_ERR_NO_METADATA),
            ("ERR_NOT_P256", PXF_ERR_NOT_P256),
            ("ERR_IMPORTED", PXF_ERR_IMPORTED),
            ("ERR_POLICY_NOT_ALWAYS", PXF_ERR_POLICY_NOT_ALWAYS),
            ("ERR_KEY_MISMATCH", PXF_ERR_KEY_MISMATCH),
            ("ERR_SERIAL_MISMATCH", PXF_ERR_SERIAL_MISMATCH),
        ];
        assert_eq!(stated, codes);
    }
}
