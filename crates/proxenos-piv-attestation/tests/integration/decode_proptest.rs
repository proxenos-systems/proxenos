// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The decode's property twins (gortyn/7.1, P7-2): no input panics it, and a
//! one-byte change to a real leaf either refuses, decodes unchanged, or moves
//! ONLY the field whose bytes it touched — the decode reads each value from
//! its own place and nowhere else.

use proptest::prelude::*;
use proxenos_piv_attestation::decode;

use crate::vectors::{all, hex, unhex};

proptest! {
    #![proptest_config(ProptestConfig { cases: 1024, ..ProptestConfig::default() })]

    #[test]
    fn random_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..2048)) {
        let _ = decode(&bytes);
    }

    #[test]
    fn a_der_shaped_prefix_never_panics(
        len in 0usize..700,
        tail in proptest::collection::vec(any::<u8>(), 0..700),
    ) {
        // A SEQUENCE header claiming `len` bytes over random content: past the
        // first byte, which random input rarely gets right.
        let mut der = vec![0x30, 0x82, (len >> 8) as u8, len as u8];
        der.extend_from_slice(&tail);
        let _ = decode(&der);
    }

    #[test]
    fn one_changed_byte_moves_only_its_own_field(
        which in 0usize..2,
        at in 0usize..601,
        byte in any::<u8>(),
    ) {
        let v = &all()[which];
        prop_assume!(at < v.leaf.len() && v.leaf[at] != byte);
        let original = decode(&v.leaf).expect("the recorded leaf decodes");
        let mut der = v.leaf.clone();
        der[at] = byte;
        let Ok(got) = decode(&der) else {
            return Ok(());
        };
        let within = |needle: &str| {
            let needle = unhex(needle);
            let start = v
                .leaf
                .windows(needle.len())
                .position(|w| w == needle.as_slice())
                .expect("a field's bytes are in the leaf");
            (start..start + needle.len()).contains(&at)
        };
        let serial_bytes = format!("0204{:08x}", v.serial);
        let firmware_bytes = format!("0403{}", hex(&[
            original.firmware.major,
            original.firmware.minor,
            original.firmware.patch,
        ]));
        if got.public_key_sec1 != original.public_key_sec1 {
            prop_assert!(within(&hex(&original.public_key_sec1)), "the key moved from byte {at}");
        }
        if got.serial != original.serial {
            prop_assert!(within(&serial_bytes), "the serial moved from byte {at}");
        }
        if got.firmware != original.firmware {
            prop_assert!(within(&firmware_bytes), "the firmware moved from byte {at}");
        }
        if got.slot != original.slot {
            prop_assert!(within("6f6e203963"), "the slot moved from byte {at}");
        }
    }
}
