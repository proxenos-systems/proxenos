// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `enroll`'s token reads against the 7.0 recordings: 39070350 after its 9c
//! key was regenerated is its own attestation, and every rule refuses on its
//! own splice.

use std::time::Duration;

use super::*;
use crate::rig::{Clock, ReplayCard, Step, recorded, recorded_one};

const SERIAL: u32 = 39_070_350;

/// The recorded leaf (chained ATTEST) through decision 18's decode, and the
/// recorded GET METADATA beside it.
fn recorded_token() -> (Attestation, KeyMetadata) {
    let clock = Clock::new();
    let (mut card, _) = ReplayCard::new(recorded("attest_9c_39070350"), &clock);
    let leaf = card::exchange(&mut card, &apdu::attest(apdu::SLOT_9C)).unwrap();
    let attestation = proxenos_piv_attestation::decode(&leaf.data).unwrap();
    let (mut card, _) = ReplayCard::new(vec![recorded_one("get_metadata_9c_regenerated")], &clock);
    (attestation, slot_metadata(&mut card).unwrap())
}

fn serial_answer(resp: &str) -> Vec<Step> {
    vec![Step::sw(&apdu::get_serial(), resp, Duration::ZERO)]
}

#[test]
fn the_recorded_token_is_its_own_attestation() {
    let (attestation, metadata) = recorded_token();
    assert_eq!(attestation.serial, SERIAL);
    let (mut card, _) =
        ReplayCard::new(vec![recorded_one("get_serial_regenerated")], &Clock::new());
    assert_eq!(
        token_is_attested(&mut card, &attestation, &metadata, SERIAL),
        Ok(())
    );
}

#[test]
fn every_disagreement_refuses() {
    let (attestation, metadata) = recorded_token();
    let token = "02542a8e9000";
    let other_key = Attestation {
        public_key_sec1: [0x04; 65],
        ..attestation.clone()
    };
    let other_serial = Attestation {
        serial: SERIAL + 1,
        ..attestation.clone()
    };
    let cases: [(&str, &Attestation, Vec<Step>, u32, Disagreement); 5] = [
        // Refused before GET SERIAL is sent.
        ("the key", &other_key, vec![], SERIAL, Disagreement::Key),
        (
            "the attested serial",
            &other_serial,
            serial_answer(token),
            SERIAL,
            Disagreement::Serial,
        ),
        // GET SERIAL answers 39070351: the attestation names another token.
        (
            "the token's serial",
            &attestation,
            serial_answer("02542a8f9000"),
            SERIAL,
            Disagreement::Serial,
        ),
        (
            "no serial",
            &attestation,
            serial_answer("6d00"),
            SERIAL,
            Disagreement::NoSerial,
        ),
        (
            "a card fault",
            &attestation,
            vec![Step::error(&apdu::get_serial(), CardError::Removed)],
            SERIAL,
            Disagreement::Card(CardError::Removed),
        ),
    ];
    for (name, attested, steps, serial, refusal) in cases {
        let (mut card, _) = ReplayCard::new(steps, &Clock::new());
        assert_eq!(
            token_is_attested(&mut card, attested, &metadata, serial),
            Err(refusal),
            "{name}"
        );
    }
}

#[test]
fn slot_metadata_refuses_each_rule() {
    let regenerated = recorded_one("get_metadata_9c_regenerated");
    let ok = crate::rig::hex(regenerated.resp.as_ref().unwrap());
    // Tag 02, PIN 03 (always) + touch 02 (always) → touch 03 (cached).
    let cached = ok.replacen("02020302", "02020303", 1);
    assert_ne!(cached, ok);
    let metadata = |resp: &str| Step::sw(&apdu::get_metadata(apdu::SLOT_9C), resp, Duration::ZERO);
    let cases: [(&str, Step, SlotRefusal); 5] = [
        ("an empty slot", metadata("6a88"), SlotRefusal::NoMetadata),
        // P-384 (algorithm 14), no point: not a key this crate reads.
        ("not P-256", metadata("0101149000"), SlotRefusal::NotP256),
        (
            "imported",
            recorded_one("get_metadata_9c_imported"),
            SlotRefusal::Imported,
        ),
        (
            "touch cached",
            metadata(&cached),
            SlotRefusal::PolicyNotAlways { pin: 3, touch: 3 },
        ),
        (
            "a card fault",
            Step::error(&apdu::get_metadata(apdu::SLOT_9C), CardError::Busy),
            SlotRefusal::Card(CardError::Busy),
        ),
    ];
    for (name, step, refusal) in cases {
        let (mut card, _) = ReplayCard::new(vec![step], &Clock::new());
        assert_eq!(slot_metadata(&mut card), Err(refusal), "{name}");
    }
}
