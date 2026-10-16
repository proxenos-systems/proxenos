// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The YubiKey PIV attestation decode (gortyn/phase-7, decision 18).
//!
//! A key GENERATED on a YubiKey's PIV applet can be attested: the token signs a
//! certificate for the slot's public key (the attestation LEAF) with its own
//! attestation key, whose certificate sits in slot `f9`. An imported key has
//! no attestation (7.0 G5: ATTEST answers `6a80`). The on-token proof
//! `enroll` relies on is the token's own answer at enroll — GET METADATA's
//! origin byte, and on Linux the card answering ATTEST — not the stored leaf:
//! its signature is never verified, so after `enroll` the leaf proves nothing
//! to the daemon, and every sign re-reads the origin from the token (the
//! gortyn/phase-7 code security review's S2 and S23, F3-1). The leaf carries
//! Yubico's extensions: the token's serial, its firmware, and the slot's PIN
//! and touch policy.
//!
//! This crate is the ONE reader of that format, with three callers: the
//! daemon's enrollment read on EVERY read (the JSON fields beside the DER are
//! a claim the daemon checks against it, never a source of truth), the Linux
//! helper's `enroll`, and the Mac helper's `enroll` through its FFI. Two
//! parsers of one private extension format would drift, so there is one, and
//! it depends on nothing but RustCrypto's `x509-cert` (strict DER, over the
//! `der` 0.8 stack proxd's default `mesh` build already links).
//!
//! **What it does NOT do:** verify the leaf's signature or its chain to
//! Yubico's root (deferred, `docs/future/0242`). A leaf whose bytes were edited
//! decodes exactly like a real one; what holds today is that every stored field
//! agrees with the leaf and that `enroll` proved one PIN + touch signature.
//!
//! **The format** (developers.yubico.com, "PIV attestation", read 2026-10-12;
//! both firmwares read at gortyn/7.0 G5, 5.7.1 and 5.8.0):
//!
//! - the subject is one common name, `YubiKey PIV Attestation ` + the attested
//!   slot in two lowercase hex digits;
//! - the key is id-ecPublicKey over prime256v1, an uncompressed point (ECCP256,
//!   the one algorithm this factor uses);
//! - `1.3.6.1.4.1.41482.3.3`, the firmware: three raw bytes, major minor patch;
//! - `1.3.6.1.4.1.41482.3.7`, the serial: a DER INTEGER;
//! - `1.3.6.1.4.1.41482.3.8`, the policy: two raw bytes, the PIN policy then
//!   the touch policy.
//!
//! Every other extension (`.3.9`, the form factor, among them) is ignored.

use std::fmt;

use x509_cert::Certificate;
use x509_cert::der::Decode as _;
use x509_cert::der::asn1::{Ia5StringRef, ObjectIdentifier, PrintableStringRef, Utf8StringRef};
use x509_cert::ext::Extension;
use x509_cert::name::Name;
use x509_cert::spki::SubjectPublicKeyInfoOwned;

/// The largest DER [`decode`] reads. A leaf is about 600 bytes (601 on both
/// firmwares at 7.0 G5); the cap matches [`MAX_ENROLLMENT_FILE_BYTES`].
pub const MAX_ATTESTATION_DER_BYTES: usize = 16 * 1024;

/// The largest enrollment file either reader admits: proxd's read of every
/// factor file (`approval/enrollment.rs`) and the Linux helper's re-read of
/// the one it signs for. Defined here, the one crate both link, so the two
/// readers cannot drift apart (#643's delta review).
pub const MAX_ENROLLMENT_FILE_BYTES: u64 = 16 * 1024;

/// The one slot a factor key may live in: 9c, PIV's DIGITAL SIGNATURE slot
/// (decision 1).
pub const SLOT_9C: u8 = 0x9c;

/// The oldest firmware [`check`] admits: 5.3 added GET METADATA, which the
/// Linux helper's readiness reads to tell a regenerated slot from the
/// enrolled key (decision 4).
pub const MIN_FIRMWARE: Firmware = Firmware {
    major: 5,
    minor: 3,
    patch: 0,
};

/// The `.3.8` PIN-policy byte for ALWAYS: a PIN for every operation.
pub const PIN_POLICY_ALWAYS: u8 = 0x03;

/// The `.3.8` touch-policy byte for ALWAYS: a touch for every operation, never
/// cached.
pub const TOUCH_POLICY_ALWAYS: u8 = 0x02;

const SUBJECT_PREFIX: &str = "YubiKey PIV Attestation ";

const COMMON_NAME: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.4.3");
const ID_EC_PUBLIC_KEY: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.2.1");
const PRIME256V1: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.3.1.7");
/// Yubico's PIV arc, `1.3.6.1.4.1.41482.3`: `.3` firmware, `.7` serial, `.8`
/// the PIN and touch policy.
const EXT_FIRMWARE: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.6.1.4.1.41482.3.3");
const EXT_SERIAL: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.6.1.4.1.41482.3.7");
const EXT_POLICY: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.6.1.4.1.41482.3.8");

/// A YubiKey firmware version. Ordered by major, then minor, then patch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Firmware {
    pub major: u8,
    pub minor: u8,
    pub patch: u8,
}

impl fmt::Display for Firmware {
    /// `5.7.1`: the spelling `ykman` prints and the enrollment file stores.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// What a leaf attests. A decoded leaf always attests PIN ALWAYS and touch
/// ALWAYS — [`decode`] refuses any other pair — so the pair is not a field:
/// a successful decode IS the `pin_touch` proof.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attestation {
    /// The slot's public key: the uncompressed SEC1 point (`04 ‖ x ‖ y`).
    pub public_key_sec1: [u8; 65],
    /// The attested slot, from the subject (`0x9c` for `…Attestation 9c`).
    pub slot: u8,
    /// The token's serial.
    pub serial: u32,
    /// The token's firmware.
    pub firmware: Firmware,
}

/// Why [`decode`] read no attestation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttestationError {
    /// More than [`MAX_ATTESTATION_DER_BYTES`].
    TooLarge,
    /// Not a YubiKey PIV attestation leaf; the text names what failed.
    Malformed(&'static str),
    /// A well-formed leaf whose slot policy is not PIN ALWAYS + touch ALWAYS:
    /// the raw `.3.8` bytes (PIN `01` never, `02` once, `03` always; touch `01`
    /// never, `02` always, `03` cached).
    PolicyRefused { pin: u8, touch: u8 },
}

impl fmt::Display for AttestationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => write!(
                f,
                "the attestation is larger than {MAX_ATTESTATION_DER_BYTES} bytes"
            ),
            Self::Malformed(what) => write!(f, "not a YubiKey PIV attestation: {what}"),
            Self::PolicyRefused { pin, touch } => write!(
                f,
                "the attested slot policy is PIN {pin:#04x}, touch {touch:#04x}; only PIN always \
                 (0x03) with touch always (0x02) is accepted"
            ),
        }
    }
}

impl std::error::Error for AttestationError {}

/// Why [`check`] refused a decoded attestation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Older than [`MIN_FIRMWARE`].
    FirmwareTooOld(Firmware),
    /// Not slot [`SLOT_9C`].
    WrongSlot(u8),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FirmwareTooOld(fw) => {
                write!(f, "firmware {fw} is older than {MIN_FIRMWARE}")
            }
            Self::WrongSlot(slot) => write!(f, "slot {slot:02x} is not {SLOT_9C:02x}"),
        }
    }
}

impl std::error::Error for Refusal {}

/// Decode an attestation leaf: the slot's public key, the slot, the serial and
/// the firmware, refusing a slot policy other than PIN ALWAYS + touch ALWAYS.
///
/// The input must be exactly one strict-DER certificate: trailing bytes refuse
/// with it. Nothing here verifies a signature (`docs/future/0242`); the policy
/// refusal is checked last, so [`AttestationError::PolicyRefused`] names an
/// otherwise well-formed leaf.
pub fn decode(der: &[u8]) -> Result<Attestation, AttestationError> {
    if der.len() > MAX_ATTESTATION_DER_BYTES {
        return Err(AttestationError::TooLarge);
    }
    let cert = Certificate::from_der(der)
        .map_err(|_| AttestationError::Malformed("not one DER X.509 certificate"))?;
    let tbs = cert.tbs_certificate();
    let slot = subject_slot(tbs.subject())?;
    let public_key_sec1 = p256_point(tbs.subject_public_key_info())?;
    let extensions = tbs.extensions().map_or(&[][..], Vec::as_slice);
    let (firmware, serial, (pin, touch)) = yubico_extensions(extensions)?;
    if (pin, touch) != (PIN_POLICY_ALWAYS, TOUCH_POLICY_ALWAYS) {
        return Err(AttestationError::PolicyRefused { pin, touch });
    }
    Ok(Attestation {
        public_key_sec1,
        slot,
        serial,
        firmware,
    })
}

/// The ONE refusal predicate (D1, ruled 2026-10-13): firmware at least
/// [`MIN_FIRMWARE`], and slot [`SLOT_9C`]. `enroll` applies it before writing
/// and the daemon on every read, so a hand-written file carrying a genuine
/// old-firmware or 9a leaf is refused where a helper's refusal never ran. The
/// serial is not an arm: `enroll` checks it against `--serial`, and a read
/// against the file name.
pub fn check(attestation: &Attestation) -> Result<(), Refusal> {
    if attestation.firmware < MIN_FIRMWARE {
        return Err(Refusal::FirmwareTooOld(attestation.firmware));
    }
    if attestation.slot != SLOT_9C {
        return Err(Refusal::WrongSlot(attestation.slot));
    }
    Ok(())
}

fn subject_slot(subject: &Name) -> Result<u8, AttestationError> {
    let mut attributes = subject.iter();
    let (Some(cn), None) = (attributes.next(), attributes.next()) else {
        return Err(AttestationError::Malformed(
            "the subject is not exactly one attribute",
        ));
    };
    if cn.oid != COMMON_NAME {
        return Err(AttestationError::Malformed(
            "the subject is not a common name",
        ));
    }
    // Yubico writes a UTF8String (G5, both firmwares); a PrintableString or
    // an IA5String spells the same characters. (A NumericString cannot hold
    // the prefix's letters.)
    let value = &cn.value;
    let name = value
        .decode_as::<Utf8StringRef<'_>>()
        .map(|s| s.as_str())
        .or_else(|_| {
            value
                .decode_as::<PrintableStringRef<'_>>()
                .map(|s| s.as_str())
        })
        .or_else(|_| value.decode_as::<Ia5StringRef<'_>>().map(|s| s.as_str()))
        .ok();
    name.and_then(|name| name.strip_prefix(SUBJECT_PREFIX))
        .and_then(lower_hex_byte)
        .ok_or(AttestationError::Malformed(
            "the subject is not `YubiKey PIV Attestation <slot>`",
        ))
}

/// Exactly two lowercase hex digits: Yubico's spelling, and one spelling per
/// slot.
fn lower_hex_byte(s: &str) -> Option<u8> {
    let digit = |b: u8| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    };
    let [hi, lo] = s.as_bytes() else {
        return None;
    };
    // At most 15 * 16 + 15 = 255: no overflow.
    Some(16 * digit(*hi)? + digit(*lo)?)
}

/// The SPKI's uncompressed P-256 point, checked SYNTACTICALLY only: the
/// algorithm, the curve OID, 65 bytes, the `04` prefix. Not that the point is
/// on the curve — every consumer re-validates that when it builds a key (the
/// daemon's `FactorPublicKey::from_sec1`, Linux enroll's
/// `VerifyingKey::from_sec1_bytes`, Mac enroll's CryptoKit `x963` init; the
/// gortyn/phase-7 code security review's S23, F3-3).
fn p256_point(spki: &SubjectPublicKeyInfoOwned) -> Result<[u8; 65], AttestationError> {
    if spki.algorithm.oid != ID_EC_PUBLIC_KEY {
        return Err(AttestationError::Malformed(
            "the key is not an elliptic-curve key",
        ));
    }
    let curve = spki
        .algorithm
        .parameters
        .as_ref()
        .and_then(|p| p.decode_as::<ObjectIdentifier>().ok());
    if curve != Some(PRIME256V1) {
        return Err(AttestationError::Malformed("the key is not on P-256"));
    }
    // `as_bytes` is `None` unless the BIT STRING has no unused bits.
    spki.subject_public_key
        .as_bytes()
        .and_then(|bytes| <[u8; 65]>::try_from(bytes).ok())
        .filter(|point| point[0] == 0x04)
        .ok_or(AttestationError::Malformed(
            "the key is not an uncompressed point",
        ))
}

/// The firmware, the serial and the `(pin, touch)` policy bytes, each from
/// exactly one extension.
fn yubico_extensions(
    extensions: &[Extension],
) -> Result<(Firmware, u32, (u8, u8)), AttestationError> {
    let (mut firmware, mut serial, mut policy) = (None, None, None);
    for ext in extensions {
        let seen = match ext.extn_id {
            EXT_FIRMWARE => &mut firmware,
            EXT_SERIAL => &mut serial,
            EXT_POLICY => &mut policy,
            _ => continue,
        };
        if seen.replace(ext.extn_value.as_bytes()).is_some() {
            return Err(AttestationError::Malformed(
                "a Yubico extension appears twice",
            ));
        }
    }
    let firmware = match firmware {
        Some(&[major, minor, patch]) => Firmware {
            major,
            minor,
            patch,
        },
        Some(_) => {
            return Err(AttestationError::Malformed(
                "the firmware extension is not three bytes",
            ));
        }
        None => return Err(AttestationError::Malformed("no firmware extension")),
    };
    let serial = der_u32(serial.ok_or(AttestationError::Malformed("no serial extension"))?).ok_or(
        AttestationError::Malformed("the serial extension is not a 32-bit DER INTEGER"),
    )?;
    let policy = match policy {
        Some(&[pin, touch]) => (pin, touch),
        Some(_) => {
            return Err(AttestationError::Malformed(
                "the policy extension is not two bytes",
            ));
        }
        None => return Err(AttestationError::Malformed("no policy extension")),
    };
    Ok((firmware, serial, policy))
}

/// A whole DER INTEGER (`02 len content`, nothing after it): non-negative,
/// minimally encoded, at most 32 bits — `der`'s strict decode.
fn der_u32(value: &[u8]) -> Option<u32> {
    u32::from_der(value).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_der_integer_reads_only_its_canonical_32_bit_form() {
        assert_eq!(
            der_u32(&[0x02, 0x04, 0x02, 0x54, 0x2a, 0x8e]),
            Some(39_070_350)
        );
        assert_eq!(der_u32(&[0x02, 0x01, 0x00]), Some(0));
        assert_eq!(
            der_u32(&[0x02, 0x05, 0x00, 0xff, 0xff, 0xff, 0xff]),
            Some(u32::MAX)
        );
        for bad in [
            &[][..],
            &[0x02],
            &[0x02, 0x00],
            &[0x03, 0x01, 0x01],
            // The length disagrees with the content, either way.
            &[0x02, 0x02, 0x01],
            &[0x02, 0x01, 0x01, 0x01],
            // Negative.
            &[0x02, 0x01, 0x80],
            // Padded: a leading zero the next byte does not need.
            &[0x02, 0x02, 0x00, 0x7f],
            // 33 bits.
            &[0x02, 0x05, 0x01, 0x00, 0x00, 0x00, 0x00],
            &[0x02, 0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01],
        ] {
            assert_eq!(der_u32(bad), None, "{bad:02x?}");
        }
    }

    #[test]
    fn a_slot_is_exactly_two_lowercase_hex_digits() {
        assert_eq!(lower_hex_byte("9c"), Some(0x9c));
        assert_eq!(lower_hex_byte("00"), Some(0));
        for bad in ["", "9", "9C", "9c ", " 9c", "9cc", "g0", "0x"] {
            assert_eq!(lower_hex_byte(bad), None, "{bad:?}");
        }
    }
}
