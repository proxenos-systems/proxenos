// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! P7-2's property twin (gortyn/7.1): over the format-2 field matrix — any
//! combination of one bad value per field — the read refuses with the FIRST
//! failing check in its documented order, never a later one, and accepts only
//! the untouched file. The table (`enrollment_tests.rs`) pins each value
//! alone; this pins the precedence between them.
//!
//! It lives in `src/`, not `tests/*_proptest.rs`: proxd is a binary crate,
//! so no integration target can reach `parse` (the crate's `Cargo.toml`
//! records this beside its `proptest` dev-dependency, and every daemon
//! property test lives in `src/`, its regressions under
//! `proptest-regressions/`).

use proptest::prelude::*;

use super::tests::{
    LEAF_FIRMWARE_580, LEAF_POLICY, Token, splice_hex, token_571, token_580, v2_name, v2_value,
};
use super::*;

/// One field's bad values: each is (the check's position in the read's order,
/// the rejection it earns, the edit). Variant 0 of every field is "untouched".
struct Field {
    variants: &'static [(u8, Rejected, Edit)],
}

/// Edits the file's JSON and its name; the two tokens are the honest file's
/// and another real one.
type Edit = fn(&mut serde_json::Value, &mut String, &Token, &Token);

fn leaf(v: &serde_json::Value) -> String {
    v["yubikey_piv"]["attestation_der_hex"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// Applied in this order, so an edit to the leaf's CONTENT (a splice) always
/// precedes an edit to its ENCODING (the uppercase hex), and a removed object
/// is removed last.
const FIELDS: &[Field] = &[
    Field {
        variants: &[(1, Rejected::Malformed, |v, _, _, _| {
            v["build_stamp"] = serde_json::json!("x");
        })],
    },
    Field {
        variants: &[
            (2, Rejected::UnknownKind, |v, _, _, _| {
                v["factor_kind"] = serde_json::json!("yubikey_fido2");
            }),
            (3, Rejected::KindDataMismatch, |v, _, _, _| {
                v["factor_kind"] = serde_json::json!("macos_secure_enclave");
            }),
        ],
    },
    Field {
        variants: &[(4, Rejected::WrongPolicy, |v, _, _, _| {
            v["policy"] = serde_json::json!("biometry_current_set");
        })],
    },
    Field {
        variants: &[
            (5, Rejected::BadPublicKey, |v, _, t, _| {
                v["public_key_sec1_hex"] = serde_json::json!(t.key_hex.to_ascii_uppercase());
            }),
            (9, Rejected::KindDataMismatch, |v, _, _, other| {
                v["public_key_sec1_hex"] = serde_json::json!(other.key_hex);
            }),
        ],
    },
    Field {
        variants: &[(6, Rejected::BadCreatedAt, |v, _, _, _| {
            v["created_at"] = serde_json::json!("yesterday");
        })],
    },
    Field {
        variants: &[(8, Rejected::AttestationRefused, |v, _, _, _| {
            v["yubikey_piv"]["attestation_der_hex"] =
                serde_json::json!(splice_hex(&leaf(v), LEAF_POLICY, "0a030804020303"));
        })],
    },
    Field {
        variants: &[
            (9, Rejected::KindDataMismatch, |v, _, _, _| {
                v["yubikey_piv"]["firmware"] = serde_json::json!("5.7.1");
            }),
            // The leaf AND the JSON say 5.2.0: they agree, and the predicate
            // refuses.
            (11, Rejected::AttestationRefused, |v, _, _, _| {
                v["yubikey_piv"]["attestation_der_hex"] =
                    serde_json::json!(splice_hex(&leaf(v), LEAF_FIRMWARE_580, "0403050200"));
                v["yubikey_piv"]["firmware"] = serde_json::json!("5.2.0");
            }),
        ],
    },
    Field {
        variants: &[(10, Rejected::BadToken, |v, _, t, _| {
            v["yubikey_piv"]["serial"] = serde_json::json!(t.serial + 1);
        })],
    },
    Field {
        variants: &[(10, Rejected::BadToken, |_, name, t, _| {
            *name = v2_name(t.serial + 1, "9c");
        })],
    },
    Field {
        variants: &[(7, Rejected::Malformed, |v, _, _, _| {
            v["yubikey_piv"]["attestation_issuer_der_hex"] = serde_json::json!("");
        })],
    },
    Field {
        variants: &[(7, Rejected::Malformed, |v, _, _, _| {
            v["yubikey_piv"]["attestation_der_hex"] =
                serde_json::json!(leaf(v).to_ascii_uppercase());
        })],
    },
    Field {
        variants: &[(3, Rejected::KindDataMismatch, |v, _, _, _| {
            v.as_object_mut().unwrap().remove("yubikey_piv");
        })],
    },
];

proptest! {
    #![proptest_config(ProptestConfig { cases: 1024, ..ProptestConfig::default() })]

    #[test]
    fn the_first_failing_check_names_the_rejection(
        choices in proptest::collection::vec(any::<u8>(), FIELDS.len()),
    ) {
        let (t, other) = (token_580(), token_571());
        let mut v = v2_value(&t);
        let mut name = v2_name(t.serial, "9c");
        let mut first: Option<(u8, Rejected)> = None;
        for (field, choice) in FIELDS.iter().zip(&choices) {
            // 0 = untouched; 1..=n picks a bad value.
            let pick = usize::from(*choice) % (field.variants.len() + 1);
            let Some(&(position, rejected, edit)) = pick.checked_sub(1).map(|i| &field.variants[i])
            else {
                continue;
            };
            edit(&mut v, &mut name, &t, &other);
            if first.is_none_or(|(at, _)| position < at) {
                first = Some((position, rejected));
            }
        }
        let got = parse(&name, &v.to_string());
        match first {
            None => prop_assert!(got.is_ok(), "{got:?}"),
            Some((_, want)) => prop_assert_eq!(got, Err(want)),
        }
    }
}
