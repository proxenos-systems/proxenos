// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The two verifier targets' shared input and checks: one input drives both
//! `verify_voucher` and `verify_basic_voucher`, so the cross-tier property is
//! checked on every execution of either target.

use std::sync::OnceLock;

use arbitrary::{Arbitrary, Unstructured};
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use prost::Message;
use proxenos_mesh_cert::{
    RelayVoucher, RelayVoucherPayload, VOUCHER_DOMAIN_LABEL, VOUCHER_TIER_BASIC,
    VOUCHER_TIER_PREMIUM, VoucherIssuerKey, issuer_key_id_of, verify_basic_voucher, verify_voucher,
};

/// The vector suite's clock and issuer scalar (`tests/format_freeze_table.rs`),
/// so the committed vouchers seed the raw half as VALID inputs.
const NOW: u64 = 1_800_000_000;
const ISSUER_SCALAR: [u8; 32] = [
    0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10,
    0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f, 0x20,
];
/// A second issuer, so the structured half covers a signer that is NOT
/// pinned, and a pinned set holding both.
const OTHER_SCALAR: [u8; 32] = [0x77; 32];

struct Keys {
    issuer: SigningKey,
    issuer_pub: Vec<u8>,
    other: SigningKey,
    other_pub: Vec<u8>,
}

fn keys() -> &'static Keys {
    static KEYS: OnceLock<Keys> = OnceLock::new();
    KEYS.get_or_init(|| Keys {
        issuer: SigningKey::from_slice(&ISSUER_SCALAR).unwrap(),
        issuer_pub: VoucherIssuerKey::from_seed(&ISSUER_SCALAR)
            .unwrap()
            .public_sec1(),
        other: SigningKey::from_slice(&OTHER_SCALAR).unwrap(),
        other_pub: VoucherIssuerKey::from_seed(&OTHER_SCALAR)
            .unwrap()
            .public_sec1(),
    })
}

/// The structured half: a payload signed by one of the two keys under the
/// voucher label, so the checks AFTER the signature are reached. The tier is
/// arbitrary, which the mint would refuse to build.
#[derive(Arbitrary, Debug)]
struct Structured {
    format_version: u32,
    root_pub_sec1: Vec<u8>,
    tier: u32,
    issued_at_unix: u64,
    expires_at_unix: u64,
    stamp_key_id: bool,
    sign_with_other: bool,
    pin_other_too: bool,
    now: u64,
}

/// First byte 0: the rest is an encoded `RelayVoucher`, verified at `NOW`
/// against the vector issuer. Anything else: the rest is `Structured`.
pub fn check(data: &[u8]) {
    let k = keys();
    let Some((&mode, rest)) = data.split_first() else {
        return;
    };
    let (voucher, pins, now): (RelayVoucher, Vec<&[u8]>, u64) = if mode == 0 {
        let Ok(v) = RelayVoucher::decode(rest) else {
            return;
        };
        (v, vec![k.issuer_pub.as_slice()], NOW)
    } else {
        let Ok(s) = Structured::arbitrary_take_rest(Unstructured::new(rest)) else {
            return;
        };
        let (signer, signer_pub) = if s.sign_with_other {
            (&k.other, &k.other_pub)
        } else {
            (&k.issuer, &k.issuer_pub)
        };
        let payload = RelayVoucherPayload {
            format_version: s.format_version,
            root_pub_sec1: s.root_pub_sec1,
            tier: s.tier,
            issued_at_unix: s.issued_at_unix,
            expires_at_unix: s.expires_at_unix,
            issuer_key_id: if s.stamp_key_id {
                issuer_key_id_of(signer_pub).to_vec()
            } else {
                vec![]
            },
        }
        .encode_to_vec();
        let mut msg = VOUCHER_DOMAIN_LABEL.to_vec();
        msg.extend_from_slice(&payload);
        let sig: Signature = signer.sign(&msg);
        let mut pins = vec![k.issuer_pub.as_slice()];
        if s.pin_other_too {
            pins.push(k.other_pub.as_slice());
        }
        (
            RelayVoucher {
                payload,
                signature: sig.to_bytes().to_vec(),
            },
            pins,
            s.now,
        )
    };

    let premium = verify_voucher(&voucher, &pins, now);
    let basic = verify_basic_voucher(&voucher, &pins, now);
    assert!(
        !(premium.is_ok() && basic.is_ok()),
        "one voucher passed both tiers"
    );
    if let Ok(v) = &premium {
        assert_eq!(
            v.tier(),
            VOUCHER_TIER_PREMIUM,
            "verify_voucher passed a non-PREMIUM tier"
        );
    }
    if basic.is_ok() {
        let tier = RelayVoucherPayload::decode(voucher.payload.as_slice())
            .expect("a verified payload decodes")
            .tier;
        assert_eq!(
            tier, VOUCHER_TIER_BASIC,
            "verify_basic_voucher passed a non-BASIC tier"
        );
    }
    // The two verifiers differ ONLY in the tier: away from the tier gate they
    // refuse with the same reason.
    if let (Err(p), Err(b)) = (&premium, &basic)
        && p.reason() != "unknown_tier"
        && b.reason() != "unknown_tier"
    {
        assert_eq!(p, b, "the verifiers diverged away from the tier gate");
    }
}
