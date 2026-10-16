// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Step 5 holds the token to enroll's key rules at every sign (gortyn/7
//! secreview S2): the enrolled key, imported or under any policy but PIN
//! ALWAYS + touch ALWAYS, is `key_invalidated`.

use std::time::Duration;

use proptest::prelude::*;

use super::*;
use crate::rig::{Clock, ReplayCard, ReplayCards, Step, hex, recorded_one, unhex};

const SERIAL: u32 = 39_070_350;

/// `get_metadata_9c_39070350`'s answer: the enrolled key, generated (`03 01
/// 01`), PIN ALWAYS + touch ALWAYS (`02 02 03 02`).
fn recorded_answer() -> String {
    hex(recorded_one("get_metadata_9c_39070350")
        .resp
        .as_ref()
        .unwrap())
}

fn enrolled() -> [u8; apdu::SEC1_P256_LEN] {
    let raw = unhex(&recorded_answer()).unwrap();
    let (data, _) = apdu::split_status(&raw).unwrap();
    apdu::parse_key_metadata(data).unwrap().public_key
}

/// The recorded answer with its policy pair and origin replaced: tags `01`
/// (algorithm), `02` (policy) and `03` (origin) lead it, so the bytes sit
/// at fixed offsets.
fn answer(pin: u8, touch: u8, origin: u8) -> Step {
    let recorded = recorded_answer();
    let (head, tail) = recorded.split_at(20);
    assert_eq!(head, "01011102020302030101", "the recorded layout");
    let spliced = format!("0101110202{pin:02x}{touch:02x}0301{origin:02x}{tail}");
    Step::sw(&apdu::get_metadata(apdu::SLOT_9C), &spliced, Duration::ZERO)
}

/// Readiness against one token answering `metadata` for 9c: a refusal is
/// confirmed by one more pass from a fresh SELECT, so a refusing script
/// carries the answer twice and a ready one goes on to the PIN counter. The
/// replay panics on any command off its script and on a step left unsent.
fn readiness(metadata: Step, ready: bool) -> Result<(), NotReady> {
    let mut steps = vec![
        recorded_one("select_piv"),
        recorded_one("get_serial_39070350"),
        recorded_one("select_piv"),
        metadata.clone(),
    ];
    if ready {
        steps.push(recorded_one("get_metadata_80_3_of_3"));
    } else {
        steps.extend([recorded_one("select_piv"), metadata]);
    }
    let (card, _) = ReplayCard::new(steps, &Clock::new());
    open_ready(&mut ReplayCards::one(card), SERIAL, &enrolled()).map(drop)
}

#[test]
fn the_enrolled_key_off_enrolls_rules_is_key_invalidated() {
    const NEVER: u8 = 0x01;
    const ONCE: u8 = 0x02;
    const CACHED: u8 = 0x03;
    const IMPORTED: u8 = 0x02;
    const GENERATED: u8 = apdu::ORIGIN_GENERATED;
    let (pin, touch) = (PIN_POLICY_ALWAYS, TOUCH_POLICY_ALWAYS);
    let refused: [(&str, Step); 6] = [
        ("touch NEVER", answer(pin, NEVER, GENERATED)),
        ("touch CACHED", answer(pin, CACHED, GENERATED)),
        ("PIN NEVER", answer(NEVER, touch, GENERATED)),
        ("PIN ONCE", answer(ONCE, touch, GENERATED)),
        ("imported", answer(pin, touch, IMPORTED)),
        ("imported, touch NEVER", answer(pin, NEVER, IMPORTED)),
    ];
    for (name, metadata) in refused {
        assert_eq!(
            readiness(metadata, false),
            Err(NotReady::KeyInvalidated),
            "{name}"
        );
    }
    // The recorded token, untouched by the splice, stays ready.
    assert_eq!(
        answer(pin, touch, GENERATED).resp,
        recorded_one("get_metadata_9c_39070350").resp
    );
    assert_eq!(
        readiness(recorded_one("get_metadata_9c_39070350"), true),
        Ok(())
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Ready exactly when the token reports enroll's rules for the enrolled
    /// key; every other policy pair or origin is `key_invalidated`. Each
    /// byte is its rule's value half the time, so every mix of kept and
    /// broken rules is drawn, the all-kept one included.
    #[test]
    fn ready_iff_generated_and_always_always(
        pin in prop_oneof![Just(PIN_POLICY_ALWAYS), any::<u8>()],
        touch in prop_oneof![Just(TOUCH_POLICY_ALWAYS), any::<u8>()],
        origin in prop_oneof![Just(apdu::ORIGIN_GENERATED), any::<u8>()],
    ) {
        let rules = (pin, touch, origin)
            == (PIN_POLICY_ALWAYS, TOUCH_POLICY_ALWAYS, apdu::ORIGIN_GENERATED);
        let expected = if rules { Ok(()) } else { Err(NotReady::KeyInvalidated) };
        prop_assert_eq!(readiness(answer(pin, touch, origin), rules), expected);
    }
}
