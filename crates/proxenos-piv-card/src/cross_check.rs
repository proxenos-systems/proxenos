// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `enroll`'s reads of the token itself (decision 18's caller 2): slot 9c's
//! GET METADATA against the key rules, then the attestation against the
//! token. The Linux helper reads the attestation off the card and the Mac
//! helper from `ykman`'s files; both check the token through THESE two
//! functions (7.2b), each mapping a refusal to its own line.

use proxenos_piv_attestation::{Attestation, PIN_POLICY_ALWAYS, TOUCH_POLICY_ALWAYS};

use crate::apdu::{self, KeyMetadata};
use crate::card::{self, CardError, Transmit};

/// Why slot 9c's key cannot be enrolled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotRefusal {
    Card(CardError),
    /// GET METADATA answered no `9000`: an empty slot, or firmware older
    /// than 5.3 (which has no GET METADATA).
    NoMetadata,
    NotP256,
    /// Imported, not generated on the token.
    Imported,
    PolicyNotAlways {
        pin: u8,
        touch: u8,
    },
}

/// Slot 9c's GET METADATA: present, P-256, generated ON the token (origin
/// 1), PIN ALWAYS + touch ALWAYS.
pub fn slot_metadata<T: Transmit + ?Sized>(tx: &mut T) -> Result<KeyMetadata, SlotRefusal> {
    let response =
        card::exchange(tx, &apdu::get_metadata(apdu::SLOT_9C)).map_err(SlotRefusal::Card)?;
    if !response.ok() {
        return Err(SlotRefusal::NoMetadata);
    }
    let metadata = apdu::parse_key_metadata(&response.data).ok_or(SlotRefusal::NotP256)?;
    if metadata.origin != apdu::ORIGIN_GENERATED {
        return Err(SlotRefusal::Imported);
    }
    if (metadata.pin_policy, metadata.touch_policy) != (PIN_POLICY_ALWAYS, TOUCH_POLICY_ALWAYS) {
        return Err(SlotRefusal::PolicyNotAlways {
            pin: metadata.pin_policy,
            touch: metadata.touch_policy,
        });
    }
    Ok(metadata)
}

/// How the token and its attestation disagree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disagreement {
    Card(CardError),
    /// GET SERIAL gave no serial.
    NoSerial,
    /// The attested public key is not slot 9c's.
    Key,
    /// The attested serial is not the token's, or not the enrolled one.
    Serial,
}

/// The attestation against the token: the attested key is GET METADATA's,
/// and the attested serial is GET SERIAL's and `serial`.
pub fn token_is_attested<T: Transmit + ?Sized>(
    tx: &mut T,
    attestation: &Attestation,
    metadata: &KeyMetadata,
    serial: u32,
) -> Result<(), Disagreement> {
    if attestation.public_key_sec1 != metadata.public_key {
        return Err(Disagreement::Key);
    }
    let response = card::exchange(tx, &apdu::get_serial()).map_err(Disagreement::Card)?;
    let token_serial = response
        .ok()
        .then(|| apdu::parse_serial(&response.data))
        .flatten()
        .ok_or(Disagreement::NoSerial)?;
    if token_serial != serial || attestation.serial != serial {
        return Err(Disagreement::Serial);
    }
    Ok(())
}

#[cfg(test)]
#[path = "cross_check_tests.rs"]
mod tests;
