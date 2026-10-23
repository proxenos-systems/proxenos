// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! G5's throwaway attestation decode (decision 18's ONE function is 7.1's, in
//! its own crate; this one only records what the DERs hold and whether they
//! agree with the APDUs). Yubico's PIV attestation, read 2026-10-12: the
//! subject CN is "YubiKey PIV Attestation <slot>"; `1.3.6.1.4.1.41482.3.3` =
//! firmware (three bytes), `.3.7` = serial (an integer), `.3.8` = PIN + touch
//! policy (two bytes), `.3.9` = form factor (one byte).

use serde_json::{Value, json};
use x509_parser::prelude::*;

use crate::piv::hex;

pub const OID_FIRMWARE: &str = "1.3.6.1.4.1.41482.3.3";
pub const OID_SERIAL: &str = "1.3.6.1.4.1.41482.3.7";
pub const OID_POLICY: &str = "1.3.6.1.4.1.41482.3.8";
pub const OID_FORM_FACTOR: &str = "1.3.6.1.4.1.41482.3.9";

#[derive(Debug, Default)]
pub struct Decoded {
    pub subject_cn: Option<String>,
    pub subject_der: Vec<u8>,
    pub issuer_der: Vec<u8>,
    pub public_key: Vec<u8>,
    pub firmware: Option<Vec<u8>>,
    pub serial: Option<u32>,
    pub policy: Option<Vec<u8>>,
    pub form_factor: Option<Vec<u8>>,
    /// Every extension: (oid, critical, raw value hex).
    pub extensions: Vec<(String, bool, String)>,
}

/// The serial extension's value: a DER INTEGER per Yubico; a bare big-endian
/// value is accepted too and RECORDED as such (the transcript says which).
fn serial_of(v: &[u8]) -> Option<u32> {
    let body = match v {
        [0x02, n, rest @ ..] if usize::from(*n) == rest.len() => rest,
        _ => v,
    };
    let body = match body {
        [0x00, rest @ ..] => rest,
        b => b,
    };
    (body.len() <= 4).then(|| body.iter().fold(0u32, |a, b| a << 8 | u32::from(*b)))
}

pub fn decode(der: &[u8]) -> Result<Decoded, String> {
    let (rest, cert) = X509Certificate::from_der(der).map_err(|e| format!("x509: {e}"))?;
    if !rest.is_empty() {
        return Err(format!(
            "{} trailing bytes after the certificate",
            rest.len()
        ));
    }
    let mut d = Decoded {
        subject_cn: cert
            .subject()
            .iter_common_name()
            .next()
            .and_then(|cn| cn.as_str().ok())
            .map(str::to_owned),
        subject_der: cert.subject().as_raw().to_vec(),
        issuer_der: cert.issuer().as_raw().to_vec(),
        public_key: cert.public_key().subject_public_key.data.to_vec(),
        ..Decoded::default()
    };
    for ext in cert.extensions() {
        let oid = ext.oid.to_id_string();
        d.extensions
            .push((oid.clone(), ext.critical, hex(ext.value)));
        match oid.as_str() {
            OID_FIRMWARE => d.firmware = Some(ext.value.to_vec()),
            OID_SERIAL => d.serial = serial_of(ext.value),
            OID_POLICY => d.policy = Some(ext.value.to_vec()),
            OID_FORM_FACTOR => d.form_factor = Some(ext.value.to_vec()),
            _ => {}
        }
    }
    Ok(d)
}

impl Decoded {
    pub fn to_json(&self) -> Value {
        json!({
            "subject_cn": self.subject_cn,
            "subject_der_hex": hex(&self.subject_der),
            "issuer_der_hex": hex(&self.issuer_der),
            "public_key_hex": hex(&self.public_key),
            "firmware_hex": self.firmware.as_deref().map(hex),
            "serial": self.serial,
            "policy_hex": self.policy.as_deref().map(hex),
            "form_factor_hex": self.form_factor.as_deref().map(hex),
            "extensions": self.extensions.iter().map(|(o, c, v)| json!({"oid": o, "critical": c, "value_hex": v})).collect::<Vec<_>>(),
        })
    }
}
