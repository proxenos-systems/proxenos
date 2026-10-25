// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The decode's table (gortyn/7.1, P7-2): the two real G5 leaves decode to
//! what 7.0's APDUs read; each value spliced into a recorded leaf decodes to
//! the SPLICED value or is refused (nothing verifies a signature, so a splice
//! is what a forged leaf looks like to the decode); the issuer never decodes
//! as a leaf; and every truncation, the cap and trailing bytes refuse.

use proxenos_piv_attestation::{
    AttestationError, Firmware, MAX_ATTESTATION_DER_BYTES, MIN_FIRMWARE, Refusal, SLOT_9C, check,
    decode,
};

use crate::vectors::{all, hex, leaf_580, splice};

/// The 5.8.0 leaf's serial extension value: INTEGER 39070350.
const SERIAL_580: &str = "020402542a8e";
/// The 5.8.0 leaf's firmware extension: OCTET STRING { 05 08 00 }.
const FIRMWARE_580: &str = "0403050800";
/// The policy extension's OID tail and value: `.3.8`, OCTET STRING { 03 02 }.
const POLICY: &str = "0a030804020302";
/// The subject's tail: "…Attestation 9c".
const SUBJECT_9C: &str = "6f6e203963";

fn malformed(der: &[u8]) -> bool {
    matches!(decode(der), Err(AttestationError::Malformed(_)))
}

#[test]
fn the_recorded_leaves_decode_to_what_the_apdus_read() {
    let vectors = all();
    assert_eq!(vectors.len(), 2, "one leaf per firmware: 5.8.0 and 5.7.1");
    for v in vectors {
        let a = decode(&v.leaf).unwrap_or_else(|e| panic!("{}: {e}", v.name));
        assert_eq!(a.serial, v.serial, "{}", v.name);
        assert_eq!(a.slot, v.slot, "{}", v.name);
        assert_eq!(a.slot, SLOT_9C, "{}", v.name);
        assert_eq!(a.firmware.to_string(), v.firmware, "{}", v.name);
        assert_eq!(
            hex(&a.public_key_sec1),
            hex(&v.public_key_sec1),
            "{}: the leaf's key is GET METADATA's",
            v.name
        );
        assert_eq!(check(&a), Ok(()), "{}", v.name);
    }
}

/// PC3-1 (the PRD's round 3): the issuer is stored, never decoded. Fed to the
/// decode by mistake, it refuses — it has no slot subject and no policy.
#[test]
fn the_f9_issuer_never_decodes_as_a_leaf() {
    for v in all() {
        assert!(malformed(&v.issuer), "{}", v.name);
    }
}

#[test]
fn a_spliced_serial_decodes_to_the_spliced_value() {
    let v = leaf_580();
    let a = decode(&splice(&v.leaf, SERIAL_580, "020402542a8f")).unwrap();
    assert_eq!(a.serial, v.serial + 1);
    assert_eq!(check(&a), Ok(()), "the serial is not the predicate's arm");
    // Not canonical, or not an unsigned 32-bit INTEGER: refused.
    for bad in [
        "020482542a8e",
        "0204005a2a8e",
        "030402542a8e",
        "020502542a8e",
    ] {
        assert!(malformed(&splice(&v.leaf, SERIAL_580, bad)), "{bad}");
    }
}

#[test]
fn a_spliced_firmware_decodes_and_the_predicate_refuses_below_5_3() {
    let v = leaf_580();
    for (fw, refused) in [
        ("050200", true),
        ("0502ff", true),
        ("040707", true),
        ("050300", false),
        ("050701", false),
        ("060000", false),
    ] {
        let a = decode(&splice(&v.leaf, FIRMWARE_580, &format!("0403{fw}"))).unwrap();
        let want = if refused {
            Err(Refusal::FirmwareTooOld(a.firmware))
        } else {
            Ok(())
        };
        assert_eq!(check(&a), want, "{} against {MIN_FIRMWARE}", a.firmware);
    }
    let a = decode(&splice(&v.leaf, FIRMWARE_580, "0403050200")).unwrap();
    assert_eq!(
        a.firmware,
        Firmware {
            major: 5,
            minor: 2,
            patch: 0
        }
    );
}

/// Exactly one policy pair decodes: PIN ALWAYS (03) + touch ALWAYS (02). Every
/// other of the 65,536 pairs — CACHED touch, ONCE PIN, NEVER either — is
/// refused with the bytes it carried.
#[test]
fn only_pin_always_with_touch_always_decodes() {
    let v = leaf_580();
    let base = v.leaf.clone();
    let hits: Vec<usize> = (0..base.len() - 7)
        .filter(|i| hex(&base[*i..*i + 7]) == POLICY)
        .collect();
    let [at] = hits[..] else {
        panic!("the policy extension occurs once: {hits:?}")
    };
    let at = at + 5;
    let mut accepted = Vec::new();
    for pin in 0..=255u8 {
        for touch in 0..=255u8 {
            let mut der = base.clone();
            der[at] = pin;
            der[at + 1] = touch;
            match decode(&der) {
                Ok(_) => accepted.push((pin, touch)),
                Err(AttestationError::PolicyRefused { pin: p, touch: t }) => {
                    assert_eq!((p, t), (pin, touch));
                }
                Err(e) => panic!("{pin:02x} {touch:02x}: {e}"),
            }
        }
    }
    assert_eq!(accepted, [(0x03, 0x02)]);
    // The named cases, by their spliced bytes.
    assert_eq!(
        decode(&splice(&v.leaf, POLICY, "0a030804020303")),
        Err(AttestationError::PolicyRefused {
            pin: 0x03,
            touch: 0x03
        }),
        "touch CACHED"
    );
    assert_eq!(
        decode(&splice(&v.leaf, POLICY, "0a030804020202")),
        Err(AttestationError::PolicyRefused {
            pin: 0x02,
            touch: 0x02
        }),
        "PIN ONCE"
    );
}

#[test]
fn a_spliced_public_key_decodes_to_the_spliced_key() {
    let (v, other) = {
        let mut vs = all();
        let i = vs.iter().position(|v| v.firmware == "5.8.0").unwrap();
        let v = vs.remove(i);
        (v, vs.remove(0))
    };
    let a = decode(&splice(
        &v.leaf,
        &hex(&v.public_key_sec1),
        &hex(&other.public_key_sec1),
    ))
    .unwrap();
    assert_eq!(hex(&a.public_key_sec1), hex(&other.public_key_sec1));
}

#[test]
fn a_spliced_9a_subject_decodes_and_the_predicate_refuses_it() {
    let v = leaf_580();
    let a = decode(&splice(&v.leaf, SUBJECT_9C, "6f6e203961")).unwrap();
    assert_eq!(a.slot, 0x9a);
    assert_eq!(check(&a), Err(Refusal::WrongSlot(0x9a)));
    // The same characters as a PrintableString or an IA5String read the
    // same; a NumericString cannot hold them.
    for tag in ["13", "16"] {
        let a = decode(&splice(
            &v.leaf,
            "0c1a59756269",
            &format!("{tag}1a59756269"),
        ))
        .unwrap();
        assert_eq!(a.slot, SLOT_9C, "string tag {tag}");
    }
    assert!(malformed(&splice(&v.leaf, "0c1a59756269", "121a59756269")));
    // "9C", "9 ", and a renamed prefix are not the subject.
    for bad in ["6f6e203943", "6f6e203920", "6f6f203963"] {
        assert!(malformed(&splice(&v.leaf, SUBJECT_9C, bad)), "{bad}");
    }
}

#[test]
fn the_key_must_be_an_uncompressed_p256_point() {
    let v = leaf_580();
    let key = hex(&v.public_key_sec1[..8]);
    for (from, to, what) in [
        (
            "06082a8648ce3d030107",
            "06082a8648ce3d030108",
            "another curve",
        ),
        (
            "06072a8648ce3d0201",
            "06072a8648ce3d0202",
            "another algorithm",
        ),
        (
            &*format!("034200{key}"),
            &*format!("034200{}", key.replacen("04", "02", 1)),
            "a compressed prefix",
        ),
        (
            &*format!("034200{key}"),
            &*format!("034201{key}"),
            "unused bits",
        ),
    ] {
        assert!(malformed(&splice(&v.leaf, from, to)), "{what}");
    }
}

#[test]
fn each_yubico_extension_is_required_once() {
    let v = leaf_580();
    for (from, to, what) in [
        // Re-numbered to `.3.10`/`.3.11`/`.3.12`, which the decode ignores.
        ("c40a03030403", "c40a030a0403", "no firmware extension"),
        ("c40a03070406", "c40a030b0406", "no serial extension"),
        ("c40a03080402", "c40a030c0402", "no policy extension"),
        // `.3.9` (the form factor) re-numbered to `.3.8`: two policies.
        (
            "c40a0309040101",
            "c40a0308040101",
            "a Yubico extension appears twice",
        ),
    ] {
        assert_eq!(
            decode(&splice(&v.leaf, from, to)),
            Err(AttestationError::Malformed(what))
        );
    }
}

#[test]
fn every_truncation_and_any_trailing_byte_refuses() {
    for v in all() {
        for n in 0..v.leaf.len() {
            assert!(malformed(&v.leaf[..n]), "{} cut at {n}", v.name);
        }
        let mut long = v.leaf.clone();
        long.push(0);
        assert!(malformed(&long), "{}", v.name);
    }
}

/// The cap is 16 KiB, the enrollment file's: 16,384 bytes are parsed (and
/// refused as no certificate), 16,385 are refused unread.
#[test]
fn the_cap_refuses_before_any_parse() {
    assert_eq!(MAX_ATTESTATION_DER_BYTES, 16_384);
    assert_eq!(decode(&vec![0u8; 16_385]), Err(AttestationError::TooLarge));
    assert!(malformed(&vec![0u8; 16_384]));
}

#[test]
fn the_errors_say_what_they_saw() {
    let policy = AttestationError::PolicyRefused {
        pin: 0x03,
        touch: 0x03,
    }
    .to_string();
    assert!(
        policy.contains("0x03") && policy.contains("touch"),
        "{policy}"
    );
    let old = Refusal::FirmwareTooOld(Firmware {
        major: 5,
        minor: 2,
        patch: 4,
    })
    .to_string();
    assert!(old.contains("5.2.4") && old.contains("5.3.0"), "{old}");
    assert_eq!(Refusal::WrongSlot(0x9a).to_string(), "slot 9a is not 9c");
}

/// Q2 (the kickoff): does the per-ask read need a cache? Run by hand:
/// `cargo nextest run -p proxenos-piv-attestation --release --run-ignored only
/// --no-capture decode_cost`.
#[test]
#[ignore = "a timing reading, run by hand"]
fn decode_cost() {
    let leaves: Vec<Vec<u8>> = all().into_iter().map(|v| v.leaf).collect();
    let rounds = 20_000u32;
    let start = std::time::Instant::now();
    for _ in 0..rounds {
        for leaf in &leaves {
            std::hint::black_box(decode(std::hint::black_box(leaf)).unwrap());
        }
    }
    let per = start.elapsed() / (rounds * u32::try_from(leaves.len()).unwrap());
    println!(
        "decode: {per:?} per leaf over {rounds} rounds x {} leaves",
        leaves.len()
    );
}
