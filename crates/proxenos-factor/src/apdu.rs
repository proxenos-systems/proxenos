// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The PIV commands the factor needs (gortyn/phase-7, P7-9), as pure functions
//! over bytes: build the command APDU, parse the response data. Promoted from
//! the 7.0 spike's `piv.rs` (its shape; the recorded exchanges in
//! `tests/vectors/recorded-7.0.json` are its vectors). The transport, and the
//! `61xx` GET RESPONSE chaining, are [`crate::card`]'s.
//!
//! Every parser is bounded: a length that runs past its buffer, a tag nested
//! deeper than the PIV objects use, or a field of the wrong size is `None`,
//! never a panic and never a partial value. The `yubikey` crate is not used
//! (the PRD's §Considered alternatives).

use zeroize::Zeroizing;

/// The PIV application identifier (NIST SP 800-73-4), truncated as YubiKeys
/// accept it.
const PIV_AID: [u8; 5] = [0xa0, 0x00, 0x00, 0x03, 0x08];

/// The PIV PIN's key reference (VERIFY's P2, GET METADATA's slot).
pub(crate) const SLOT_PIN: u8 = 0x80;

/// The approval key's slot (decision 4: `9c`, Digital Signature).
pub(crate) const SLOT_9C: u8 = proxenos_piv_attestation::SLOT_9C;

/// GENERAL AUTHENTICATE's algorithm reference for ECC P-256.
const ALG_ECCP256: u8 = 0x11;

/// `9000`: success.
pub(crate) const SW_OK: u16 = 0x9000;
/// `6982`: security status not satisfied. After a VERIFY it is GENERAL
/// AUTHENTICATE's answer when the touch window expires (7.0, G2: 14.46–14.49 s).
pub(crate) const SW_SECURITY_STATUS: u16 = 0x6982;
/// `6a88`: referenced data not found (an empty key slot).
pub(crate) const SW_NOT_FOUND: u16 = 0x6a88;
/// `6a82`: file or application not found (an erased object).
pub(crate) const SW_FILE_NOT_FOUND: u16 = 0x6a82;
/// `6983`: the PIN is blocked.
pub(crate) const SW_PIN_BLOCKED: u16 = 0x6983;

/// A PIV PIN is 6 to 8 bytes (SP 800-73-4 §3.2.1), padded with `ff` to 8.
pub(crate) const PIN_LEN: std::ops::RangeInclusive<usize> = 6..=8;

/// GET METADATA's origin value for a key generated ON the token.
#[cfg_attr(
    all(target_os = "linux", not(test)),
    expect(dead_code, reason = "enroll's (P7-8), the milestone's second sub-PR")
)]
pub(crate) const ORIGIN_GENERATED: u8 = 0x01;

/// The length of an uncompressed SEC1 P-256 point.
pub(crate) const SEC1_P256_LEN: usize = 65;

/// SELECT the PIV application.
pub(crate) fn select() -> Vec<u8> {
    let mut apdu = vec![0x00, 0xa4, 0x04, 0x00, PIV_AID.len() as u8];
    apdu.extend_from_slice(&PIV_AID);
    apdu.push(0x00);
    apdu
}

/// GET SERIAL (YubiKey, firmware 5+): four bytes, big-endian.
pub(crate) fn get_serial() -> [u8; 5] {
    [0x00, 0xf8, 0x00, 0x00, 0x00]
}

/// GET METADATA (YubiKey, firmware 5.3+) for a key slot or the PIN.
pub(crate) fn get_metadata(slot: u8) -> [u8; 5] {
    [0x00, 0xf7, 0x00, slot, 0x00]
}

/// ATTEST (YubiKey): the slot's attestation certificate, signed by f9.
#[cfg_attr(
    all(target_os = "linux", not(test)),
    expect(dead_code, reason = "enroll's (P7-8), the milestone's second sub-PR")
)]
pub(crate) fn attest(slot: u8) -> [u8; 5] {
    [0x00, 0xf9, slot, 0x00, 0x00]
}

/// GET DATA for the f9 attestation certificate's object (`5fff01`).
#[cfg_attr(
    all(target_os = "linux", not(test)),
    expect(dead_code, reason = "enroll's (P7-8), the milestone's second sub-PR")
)]
pub(crate) fn get_f9_certificate() -> [u8; 11] {
    [
        0x00, 0xcb, 0x3f, 0xff, 0x05, 0x5c, 0x03, 0x5f, 0xff, 0x01, 0x00,
    ]
}

/// GET RESPONSE for the rest of a `61xx` answer.
pub(crate) fn get_response(remaining: u8) -> [u8; 5] {
    [0x00, 0xc0, 0x00, 0x00, remaining]
}

/// VERIFY the PIN, or `None` for a PIN no token would accept (outside
/// [`PIN_LEN`]) — which is never sent, so it spends no retry. The APDU holds
/// the PIN, so it is zeroized on drop like the PIN itself.
pub(crate) fn verify(pin: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    if !PIN_LEN.contains(&pin.len()) {
        return None;
    }
    let mut apdu = Zeroizing::new(Vec::with_capacity(13));
    apdu.extend_from_slice(&[0x00, 0x20, 0x00, SLOT_PIN, 0x08]);
    apdu.extend_from_slice(pin);
    apdu.resize(13, 0xff);
    Some(apdu)
}

/// GENERAL AUTHENTICATE, slot 9c, ECC P-256, over a 32-byte digest: the
/// token blinks and waits for the touch inside this command.
pub(crate) fn general_authenticate(digest: &[u8; 32]) -> Vec<u8> {
    // 7C 24 { 82 00 (response requested), 81 20 <digest> (challenge) }
    let mut apdu = vec![0x00, 0x87, ALG_ECCP256, SLOT_9C, 0x26, 0x7c, 0x24];
    apdu.extend_from_slice(&[0x82, 0x00, 0x81, 0x20]);
    apdu.extend_from_slice(digest);
    apdu.push(0x00);
    apdu
}

/// The data and the status word of one raw R-APDU, or `None` when it is
/// shorter than a status word.
pub(crate) fn split_status(raw: &[u8]) -> Option<(&[u8], u16)> {
    let (data, sw) = raw.split_at_checked(raw.len().checked_sub(2)?)?;
    Some((data, u16::from_be_bytes([sw[0], sw[1]])))
}

/// GET SERIAL's data.
pub(crate) fn parse_serial(data: &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes(data.try_into().ok()?))
}

/// A key slot's GET METADATA (Yubico's PIV extensions: `01` algorithm, `02`
/// PIN + touch policy, `03` origin, `04` public key).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KeyMetadata {
    pub(crate) algorithm: u8,
    pub(crate) pin_policy: u8,
    pub(crate) touch_policy: u8,
    /// [`ORIGIN_GENERATED`] or `02` (imported).
    pub(crate) origin: u8,
    /// The uncompressed SEC1 point (tag `86` inside tag `04`).
    pub(crate) public_key: [u8; SEC1_P256_LEN],
}

/// A P-256 key slot's GET METADATA, or `None` unless every field is present,
/// once, and well-formed — a slot holding another algorithm has no 65-byte
/// point and is `None` too.
pub(crate) fn parse_key_metadata(data: &[u8]) -> Option<KeyMetadata> {
    let (mut algorithm, mut policy, mut origin, mut public_key) = (None, None, None, None);
    for item in Tlvs(data) {
        let (tag, value) = item?;
        let seen = match tag {
            0x01 => algorithm.replace(single(value)?).is_some(),
            0x02 => policy.replace(<[u8; 2]>::try_from(value).ok()?).is_some(),
            0x03 => origin.replace(single(value)?).is_some(),
            0x04 => {
                let mut inner = Tlvs(value);
                let (0x86, point) = inner.next()?? else {
                    return None;
                };
                if inner.next().is_some() {
                    return None;
                }
                public_key
                    .replace(<[u8; SEC1_P256_LEN]>::try_from(point).ok()?)
                    .is_some()
            }
            _ => false,
        };
        if seen {
            return None;
        }
    }
    let [pin_policy, touch_policy] = policy?;
    Some(KeyMetadata {
        algorithm: algorithm?,
        pin_policy,
        touch_policy,
        origin: origin?,
        public_key: public_key?,
    })
}

/// The PIN's GET METADATA: tag `06` = (total, remaining) retries.
pub(crate) fn parse_pin_retries(data: &[u8]) -> Option<(u8, u8)> {
    for item in Tlvs(data) {
        if let (0x06, value) = item? {
            let [total, remaining] = <[u8; 2]>::try_from(value).ok()?;
            return Some((total, remaining));
        }
    }
    None
}

/// The DER ECDSA signature inside GENERAL AUTHENTICATE's `7C { 82 <der> }`.
pub(crate) fn parse_signature(data: &[u8]) -> Option<&[u8]> {
    only_child(data, 0x7c, 0x82)
}

/// The certificate inside GET DATA's `53 { 70 <der> 71 <info> … }`.
#[cfg_attr(
    all(target_os = "linux", not(test)),
    expect(dead_code, reason = "enroll's (P7-8), the milestone's second sub-PR")
)]
pub(crate) fn parse_certificate_object(data: &[u8]) -> Option<&[u8]> {
    let mut outer = Tlvs(data);
    let (0x53, object) = outer.next()?? else {
        return None;
    };
    if outer.next().is_some() {
        return None;
    }
    Tlvs(object).find_map(|item| match item {
        Some((0x70, der)) => Some(Some(der)),
        Some(_) => None,
        None => Some(None),
    })?
}

/// `data` is exactly one `outer` TLV; return its first `inner` child.
fn only_child(data: &[u8], outer: u32, inner: u32) -> Option<&[u8]> {
    let mut items = Tlvs(data);
    let (tag, value) = items.next()??;
    if tag != outer || items.next().is_some() {
        return None;
    }
    Tlvs(value).find_map(|item| match item {
        Some((t, v)) if t == inner => Some(Some(v)),
        Some(_) => None,
        None => Some(None),
    })?
}

fn single(value: &[u8]) -> Option<u8> {
    match value {
        [b] => Some(*b),
        _ => None,
    }
}

/// The BER-TLVs of a buffer, in order: `Some((tag, value))` per item, and one
/// `None` (then the end) at the first malformed item, so a caller can tell a
/// clean end from a broken one. Tags of one to three bytes; lengths up to
/// `82 xx xx` — the PIV objects need no more.
struct Tlvs<'a>(&'a [u8]);

impl<'a> Iterator for Tlvs<'a> {
    type Item = Option<(u32, &'a [u8])>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.0.is_empty() {
            return None;
        }
        let parsed = tlv(self.0);
        self.0 = match parsed {
            Some((_, _, rest)) => rest,
            None => &[],
        };
        Some(parsed.map(|(tag, value, _)| (tag, value)))
    }
}

/// One BER-TLV at the head of `b`: (tag, value, rest).
fn tlv(b: &[u8]) -> Option<(u32, &[u8], &[u8])> {
    let mut i = 0;
    let first = *b.first()?;
    let mut tag = u32::from(first);
    i += 1;
    if first & 0x1f == 0x1f {
        // Multi-byte tag: continuation bytes have bit 8 set; at most two.
        loop {
            let next = *b.get(i)?;
            tag = tag << 8 | u32::from(next);
            i += 1;
            if next & 0x80 == 0 {
                break;
            }
            if i >= 3 {
                return None;
            }
        }
    }
    let (len, len_bytes) = match *b.get(i)? {
        n if n < 0x80 => (usize::from(n), 1),
        0x81 => (usize::from(*b.get(i + 1)?), 2),
        0x82 => (
            usize::from(*b.get(i + 1)?) << 8 | usize::from(*b.get(i + 2)?),
            3,
        ),
        _ => return None,
    };
    let start = i + len_bytes;
    let value = b.get(start..start.checked_add(len)?)?;
    Some((tag, value, &b[start + len..]))
}

#[cfg(test)]
#[path = "apdu_tests.rs"]
pub(crate) mod tests;
