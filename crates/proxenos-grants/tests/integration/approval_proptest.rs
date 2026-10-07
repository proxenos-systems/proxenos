// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The approval verify's one-way property, generated (gortyn/phase-6, P6-2):
//! a signature over request R verifies for R, and for no request that differs
//! from R in any one field. The table twin is `approval_table`.

use proptest::prelude::*;
use proxenos_grants::approval::{ApprovalRequest, SshSignApproval};

use crate::approval_table::{public_key, sign, signing_key};

/// Each case signs once and verifies twice; 256 keeps the PR run short while
/// still visiting every mutation arm many times. Override via `PROPTEST_CASES`.
const CASES: u32 = 256;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

#[derive(Debug, Clone)]
struct Fields {
    nonce: [u8; 32],
    key_blob: Vec<u8>,
    data: Vec<u8>,
    flags: u32,
    grant_id: String,
    sandbox_id: String,
}

impl Fields {
    fn request(&self) -> ApprovalRequest {
        ApprovalRequest::ssh_sign(
            &self.nonce,
            &SshSignApproval {
                key_blob: &self.key_blob,
                data: &self.data,
                flags: self.flags,
                grant_id: &self.grant_id,
                sandbox_id: &self.sandbox_id,
            },
        )
    }
}

fn fields() -> impl Strategy<Value = Fields> {
    (
        any::<[u8; 32]>(),
        proptest::collection::vec(any::<u8>(), 0..64),
        proptest::collection::vec(any::<u8>(), 0..256),
        prop_oneof![Just(0u32), Just(2), Just(4), any::<u32>()],
        "[a-z0-9-]{0,24}",
        "[a-f0-9-]{0,36}",
    )
        .prop_map(
            |(nonce, key_blob, data, flags, grant_id, sandbox_id)| Fields {
                nonce,
                key_blob,
                data,
                flags,
                grant_id,
                sandbox_id,
            },
        )
}

/// Change exactly one field, always to a different value.
fn mutate(f: &Fields, arm: u8, byte: u8) -> Fields {
    let mut m = f.clone();
    match arm % 6 {
        0 => m.nonce[usize::from(byte) % 32] ^= 1 | byte,
        1 => m.key_blob.push(byte),
        2 => m.data.push(byte),
        3 => m.flags ^= 1 << (byte % 32),
        4 => m.grant_id.push('x'),
        _ => m.sandbox_id.push('0'),
    }
    m
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn a_signature_verifies_only_for_its_own_request(
        f in fields(), arm in any::<u8>(), byte in any::<u8>(), seed in 1u8..=255,
    ) {
        let key = signing_key(seed);
        let enrolled = public_key(&key);
        let request = f.request();
        let signature = sign(&key, request.as_bytes());
        prop_assert!(enrolled.verify(&request, &signature));

        let changed = mutate(&f, arm, byte).request();
        prop_assert_ne!(&changed, &request);
        prop_assert!(!enrolled.verify(&changed, &signature));
    }
}
