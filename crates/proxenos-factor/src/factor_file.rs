// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The enrollment file `sign` is handed: format 2, kind `yubikey_piv`
//! (decision 4). The daemon's read (`approval/enrollment.rs::parse_v2`) is the
//! check that matters — it re-derives every field from the attestation on
//! every read before it spawns this helper. The helper reads the shape again,
//! strictly, for the two values it uses: the serial it pins, and the public
//! key readiness step 5 compares with the slot's. It decodes no attestation
//! at `sign` (decision 18: the helper's decode is `enroll`'s).

use std::io::Read as _;
use std::path::Path;

use serde::Deserialize;

use crate::apdu::SEC1_P256_LEN;
use crate::protocol::unhex;

/// The largest file read: two DER certificates, each under the attestation
/// crate's bound, hex-encoded, plus the JSON around them.
const MAX_FILE_BYTES: u64 = 4 * proxenos_piv_attestation::MAX_ATTESTATION_DER_BYTES as u64 + 4096;

/// What `sign` needs from the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Enrolled {
    pub(crate) serial: u32,
    pub(crate) public_key: [u8; SEC1_P256_LEN],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileV2 {
    format: u32,
    factor_kind: String,
    policy: String,
    public_key_sec1_hex: String,
    // Read by the daemon; declared so `deny_unknown_fields` admits them.
    #[allow(dead_code)]
    created_at: String,
    yubikey_piv: YubikeyPiv,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct YubikeyPiv {
    serial: u32,
    slot: String,
    #[allow(dead_code)]
    firmware: String,
    #[allow(dead_code)]
    attestation_der_hex: String,
    #[allow(dead_code)]
    attestation_issuer_der_hex: String,
}

/// Read and check the file, or `None` (the caller's `helper_unavailable`,
/// before `ready`).
pub(crate) fn read(path: &Path) -> Option<Enrolled> {
    let mut text = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_FILE_BYTES + 1)
        .read_to_string(&mut text)
        .ok()?;
    if text.len() as u64 > MAX_FILE_BYTES {
        return None;
    }
    parse(&text)
}

pub(crate) fn parse(text: &str) -> Option<Enrolled> {
    let file: FileV2 = serde_json::from_str(text).ok()?;
    let ok = file.format == 2
        && file.factor_kind == "yubikey_piv"
        && file.policy == "pin_touch"
        && file.yubikey_piv.slot == "9c";
    if !ok {
        return None;
    }
    let public_key = <[u8; SEC1_P256_LEN]>::try_from(unhex(&file.public_key_sec1_hex)?).ok()?;
    (public_key[0] == 0x04).then_some(Enrolled {
        serial: file.yubikey_piv.serial,
        public_key,
    })
}
