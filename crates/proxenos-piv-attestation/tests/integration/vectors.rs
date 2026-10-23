// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The recorded G5 vectors (gortyn/7.0): two real 9c attestation leaves, one
//! per firmware, with the values the APDUs read beside them.

pub(crate) struct Vector {
    pub name: String,
    pub firmware: String,
    pub serial: u32,
    pub slot: u8,
    pub public_key_sec1: Vec<u8>,
    pub leaf: Vec<u8>,
    pub issuer: Vec<u8>,
}

pub(crate) fn unhex(s: &str) -> Vec<u8> {
    assert!(s.len().is_multiple_of(2), "odd hex");
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("vector hex"))
        .collect()
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn all() -> Vec<Vector> {
    let text = include_str!("../vectors/attestation-g5-v1.json");
    let doc: serde_json::Value = serde_json::from_str(text).expect("vector json");
    doc["vectors"]
        .as_array()
        .expect("vectors")
        .iter()
        .map(|v| {
            let s = |k: &str| v[k].as_str().expect(k).to_owned();
            Vector {
                name: s("name"),
                firmware: s("firmware"),
                serial: u32::try_from(v["serial"].as_u64().expect("serial")).expect("u32"),
                slot: u8::from_str_radix(&s("slot"), 16).expect("slot"),
                public_key_sec1: unhex(&s("public_key_sec1_hex")),
                leaf: unhex(&s("leaf_der_hex")),
                issuer: unhex(&s("issuer_der_hex")),
            }
        })
        .collect()
}

/// The fw 5.8.0 leaf (39070350), the splice base.
pub(crate) fn leaf_580() -> Vector {
    all()
        .into_iter()
        .find(|v| v.firmware == "5.8.0")
        .expect("the 5.8.0 vector")
}

/// `der` with the ONE occurrence of `from` replaced by `to` (same length, so
/// no DER length moves). Panics unless `from` occurs exactly once.
pub(crate) fn splice(der: &[u8], from: &str, to: &str) -> Vec<u8> {
    let (from, to) = (unhex(from), unhex(to));
    assert_eq!(from.len(), to.len(), "a splice keeps the length");
    let hits: Vec<usize> = der
        .windows(from.len())
        .enumerate()
        .filter(|(_, w)| *w == from.as_slice())
        .map(|(i, _)| i)
        .collect();
    assert_eq!(
        hits.len(),
        1,
        "splice target {} must occur once",
        hex(&from)
    );
    let mut out = der.to_vec();
    out[hits[0]..hits[0] + to.len()].copy_from_slice(&to);
    out
}
