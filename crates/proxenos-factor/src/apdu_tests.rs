// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! P7-9: every builder against the command 7.0 sent to a real token, every
//! parser against the response it got back, and the bounds.

use proptest::prelude::*;

use super::*;
use crate::protocol::unhex;
use crate::rig::{recorded, recorded_one};

const PUBLIC_KEY_39070350: &str = "0433ce403c1e60c661e234ac8925785cd65b3a7a2df9abbbc2fa586314c5f6107af33c58b180a1685ed856a92466b8395d07113dee8cfd4ad49483522412214be2";

/// The SHA-256 of 7.0's G1 request (`M7.0-g1-vector.txt`).
pub(crate) const G1_DIGEST: &str =
    "d82c409b99d0bc6ae4410ec33e7a384a7092cdd0cba687e1bfacbe2afe8013b1";

fn data(name: &str) -> Vec<u8> {
    let raw = recorded_one(name).resp.unwrap();
    let (data, sw) = split_status(&raw).unwrap();
    assert_eq!(sw, SW_OK, "{name}");
    data.to_vec()
}

#[test]
fn every_builder_is_the_command_the_token_answered() {
    let digest: [u8; 32] = unhex(G1_DIGEST).unwrap().try_into().unwrap();
    let table: [(&str, Vec<u8>); 7] = [
        ("select_piv", select()),
        ("get_serial_39070350", get_serial().to_vec()),
        ("get_metadata_9c_39070350", get_metadata(SLOT_9C).to_vec()),
        ("get_metadata_80_3_of_3", get_metadata(SLOT_PIN).to_vec()),
        (
            "general_authenticate_g1_signed",
            general_authenticate(&digest),
        ),
        ("attest_9c_39070350", attest(SLOT_9C).to_vec()),
        ("get_data_f9_39070350", get_f9_certificate().to_vec()),
    ];
    for (name, built) in table {
        assert_eq!(recorded(name)[0].cmd, built, "{name}");
    }
    // The chained rounds were GET RESPONSE with the remaining length.
    let chained = recorded("attest_9c_39070350");
    let remaining = chained[0].resp.as_ref().unwrap().last().copied().unwrap();
    assert_eq!(chained[1].cmd, get_response(remaining));
}

#[test]
fn verify_pads_a_pin_of_six_to_eight_and_refuses_any_other_length() {
    assert_eq!(
        verify(b"123456").unwrap().as_slice(),
        unhex("0020008008313233343536ffff").unwrap()
    );
    assert_eq!(
        verify(b"12345678").unwrap().as_slice(),
        unhex("00200080083132333435363738").unwrap()
    );
    // The recorded VERIFY's header is exactly the built one's.
    assert!(
        verify(b"1234567")
            .unwrap()
            .starts_with(&recorded_one("verify_ok").cmd)
    );
    for pin in [&b""[..], b"1", b"12345", b"123456789"] {
        assert!(verify(pin).is_none(), "{} bytes", pin.len());
    }
}

#[test]
fn the_recorded_responses_parse() {
    assert_eq!(parse_serial(&data("get_serial_39070350")), Some(39_070_350));
    assert_eq!(parse_serial(&data("get_serial_31781758")), Some(31_781_758));

    let generated = parse_key_metadata(&data("get_metadata_9c_39070350")).unwrap();
    assert_eq!(generated.algorithm, 0x11);
    assert_eq!(
        (generated.pin_policy, generated.touch_policy),
        (
            proxenos_piv_attestation::PIN_POLICY_ALWAYS,
            proxenos_piv_attestation::TOUCH_POLICY_ALWAYS
        )
    );
    assert_eq!(generated.origin, ORIGIN_GENERATED);
    assert_eq!(
        generated.public_key.to_vec(),
        unhex(PUBLIC_KEY_39070350).unwrap()
    );

    let imported = parse_key_metadata(&data("get_metadata_9c_imported")).unwrap();
    assert_eq!(imported.origin, 0x02);
    assert_ne!(imported.public_key, generated.public_key);

    assert_eq!(
        parse_pin_retries(&data("get_metadata_80_3_of_3")),
        Some((3, 3))
    );

    let signed = data("general_authenticate_g1_signed");
    let signature = parse_signature(&signed).unwrap();
    assert_eq!(signature[0], 0x30, "DER SEQUENCE");
}

#[test]
fn a_slot_holding_no_p256_point_is_no_metadata() {
    let good = data("get_metadata_9c_39070350");
    // Drop the trailing public-key TLV (tag 04, 0x43 bytes + 2 header).
    let without_key = &good[..good.len() - 0x45];
    assert!(parse_key_metadata(without_key).is_none());
    // A duplicate field is refused, never "the last one wins".
    let mut doubled = good.clone();
    doubled.extend_from_slice(&[0x03, 0x01, 0x01]);
    assert!(parse_key_metadata(&doubled).is_none());
    // A point one byte short.
    let mut short = without_key.to_vec();
    short.extend_from_slice(&[0x04, 0x42, 0x86, 0x40]);
    short.extend_from_slice(&[0u8; 64]);
    assert!(parse_key_metadata(&short).is_none());
}

#[test]
fn a_length_past_the_buffer_is_none_never_a_panic() {
    let table: [(&str, &[u8]); 6] = [
        ("empty", &[]),
        ("tag only", &[0x7c]),
        ("length past end", &[0x7c, 0x05, 0x82, 0x01]),
        ("long form past end", &[0x7c, 0x82, 0xff, 0xff, 0x00]),
        ("four-byte length", &[0x7c, 0x83, 0x00, 0x00, 0x01, 0x00]),
        ("tag runs on", &[0x5f, 0xff, 0xff, 0xff, 0x01, 0x00]),
    ];
    for (name, bytes) in table {
        assert!(parse_signature(bytes).is_none(), "{name}");
        assert!(parse_key_metadata(bytes).is_none(), "{name}");
        assert!(parse_certificate_object(bytes).is_none(), "{name}");
    }
    assert!(split_status(&[0x90]).is_none());
    assert_eq!(split_status(&[0x90, 0x00]), Some((&[][..], SW_OK)));
}

#[test]
fn the_signature_is_the_one_child_of_one_dynamic_auth_template() {
    let good = data("general_authenticate_g1_signed");
    let mut trailing = good.clone();
    trailing.extend_from_slice(&[0x7c, 0x00]);
    assert!(parse_signature(&trailing).is_none(), "a second template");
    let mut wrong_outer = good.clone();
    wrong_outer[0] = 0x7d;
    assert!(parse_signature(&wrong_outer).is_none());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// No byte string panics a parser.
    #[test]
    fn no_input_panics_a_parser(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
        let _ = parse_key_metadata(&bytes);
        let _ = parse_pin_retries(&bytes);
        let _ = parse_signature(&bytes);
        let _ = parse_certificate_object(&bytes);
        let _ = parse_serial(&bytes);
        let _ = split_status(&bytes);
    }
}
