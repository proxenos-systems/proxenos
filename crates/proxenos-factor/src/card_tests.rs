// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The exchange's chaining bounds, and serial pinning.

use std::time::Duration;

use super::*;
use crate::rig::{Clock, ReplayCard, ReplayCards, Step, recorded, recorded_one};

#[test]
fn a_chained_attestation_reassembles_and_decodes() {
    let clock = Clock::new();
    let (mut card, _) = ReplayCard::new(recorded("attest_9c_39070350"), &clock);
    let response = exchange(&mut card, &apdu::attest(apdu::SLOT_9C)).unwrap();
    assert!(response.ok());
    let attestation = proxenos_piv_attestation::decode(&response.data).unwrap();
    assert_eq!(attestation.serial, 39_070_350);
    assert_eq!(attestation.slot, apdu::SLOT_9C);

    let (mut card, _) = ReplayCard::new(recorded("get_data_f9_39070350"), &clock);
    let object = exchange(&mut card, &apdu::get_f9_certificate()).unwrap();
    let der = apdu::parse_certificate_object(&object.data).unwrap();
    assert_eq!(der[0], 0x30, "a DER certificate");
}

#[test]
fn a_response_with_no_status_word_or_an_endless_chain_is_malformed() {
    let clock = Clock::new();
    let (mut card, _) = ReplayCard::new(
        vec![Step::sw(&apdu::get_serial(), "90", Duration::ZERO)],
        &clock,
    );
    assert_eq!(
        exchange(&mut card, &apdu::get_serial()),
        Err(CardError::Malformed)
    );

    // 61xx forever: bounded in rounds.
    let mut steps = vec![Step::sw(&apdu::attest(0x9c), "aa61ff", Duration::ZERO)];
    for _ in 0..MAX_CHAINED {
        steps.push(Step::sw(
            &apdu::get_response(0xff),
            "aa61ff",
            Duration::ZERO,
        ));
    }
    let (mut card, _) = ReplayCard::new(steps, &clock);
    assert_eq!(
        exchange(&mut card, &apdu::attest(0x9c)),
        Err(CardError::Malformed)
    );

    // Over the byte bound: refused as soon as it passes it.
    let chunk = format!("{}61ff", "ab".repeat(255));
    let mut steps = vec![Step::sw(&apdu::attest(0x9c), &chunk, Duration::ZERO)];
    let rounds = MAX_RESPONSE_BYTES / 255;
    for _ in 0..rounds {
        steps.push(Step::sw(&apdu::get_response(0xff), &chunk, Duration::ZERO));
    }
    let (mut card, _) = ReplayCard::new(steps, &clock);
    assert_eq!(
        exchange(&mut card, &apdu::attest(0x9c)),
        Err(CardError::Malformed)
    );
}

fn token(
    serial_step: &str,
    clock: &Clock,
) -> (
    ReplayCard,
    std::rc::Rc<std::cell::RefCell<crate::rig::Sent>>,
) {
    ReplayCard::new(
        vec![recorded_one("select_piv"), recorded_one(serial_step)],
        clock,
    )
}

#[test]
fn only_the_enrolled_serial_is_opened_and_a_foreign_token_gets_select_and_serial_only() {
    let clock = Clock::new();
    let (foreign, foreign_sent) = token("get_serial_31781758", &clock);
    let (ours, _) = token("get_serial_39070350", &clock);
    let mut cards = ReplayCards {
        readers: Ok(vec![
            (c"reader A".to_owned(), Ok(foreign)),
            (c"reader B".to_owned(), Ok(ours)),
        ]),
    };
    let _card = open_pinned(&mut cards, 39_070_350).unwrap();
    assert_eq!(foreign_sent.borrow().instructions(), vec![0xa4, 0xf8]);
}

#[test]
fn readiness_steps_one_to_three_map_in_order() {
    let clock = Clock::new();
    let open = |readers| open_pinned(&mut ReplayCards { readers }, 39_070_350).map(|_| ());

    assert_eq!(
        open(Err(CardError::Unavailable)),
        Err(OpenFailure::Unavailable)
    );
    assert_eq!(open(Ok(vec![])), Err(OpenFailure::Absent));
    let (other, _) = token("get_serial_31781758", &clock);
    assert_eq!(
        open(Ok(vec![(c"a".to_owned(), Ok(other))])),
        Err(OpenFailure::Absent)
    );
    assert_eq!(
        open(Ok(vec![(c"a".to_owned(), Err(CardError::Busy))])),
        Err(OpenFailure::Busy)
    );
    // Busy wins over absent: the held reader may be the enrolled token.
    let (other, _) = token("get_serial_31781758", &clock);
    assert_eq!(
        open(Ok(vec![
            (c"a".to_owned(), Err(CardError::Busy)),
            (c"b".to_owned(), Ok(other)),
        ])),
        Err(OpenFailure::Busy)
    );
    // A card that left mid-connect is skipped, not busy.
    assert_eq!(
        open(Ok(vec![(c"a".to_owned(), Err(CardError::Removed))])),
        Err(OpenFailure::Absent)
    );
    // A card with no PIV applet is skipped after SELECT alone.
    let (no_piv, sent) = ReplayCard::new(
        vec![Step::sw(&apdu::select(), "6a82", Duration::ZERO)],
        &clock,
    );
    assert_eq!(
        open(Ok(vec![(c"a".to_owned(), Ok(no_piv))])),
        Err(OpenFailure::Absent)
    );
    assert_eq!(sent.borrow().instructions(), vec![0xa4]);
    // A transaction error mid-identification counts as busy.
    let (contended, _) =
        ReplayCard::new(vec![Step::error(&apdu::select(), CardError::Other)], &clock);
    assert_eq!(
        open(Ok(vec![(c"a".to_owned(), Ok(contended))])),
        Err(OpenFailure::Busy)
    );
    // A mute or unpowered card at connect cannot be identified and may be
    // anyone's (a card left in a laptop's reader): skipped, so an unplugged
    // YubiKey still reads absent...
    assert_eq!(
        open(Ok(vec![(c"a".to_owned(), Err(CardError::Reset))])),
        Err(OpenFailure::Absent)
    );
    // ...but a reset after our connect is another client acting on the card
    // mid-identification: busy, never absent.
    let (reset, _) = ReplayCard::new(vec![Step::error(&apdu::select(), CardError::Reset)], &clock);
    assert_eq!(
        open(Ok(vec![(c"a".to_owned(), Ok(reset))])),
        Err(OpenFailure::Busy)
    );
    // The service going away mid-scan is step 1, not "absent".
    assert_eq!(
        open(Ok(vec![(c"a".to_owned(), Err(CardError::Unavailable))])),
        Err(OpenFailure::Unavailable)
    );
    // ...whether it goes at connect or mid-identification.
    let (dropped, _) = ReplayCard::new(
        vec![Step::error(&apdu::select(), CardError::Unavailable)],
        &clock,
    );
    assert_eq!(
        open(Ok(vec![(c"a".to_owned(), Ok(dropped))])),
        Err(OpenFailure::Unavailable)
    );
}
