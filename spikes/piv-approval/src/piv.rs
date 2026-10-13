// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The APDU module — the piece 7.2a promotes on GO (its SHAPE, not this file;
//! the PRD's §Size is re-derived from this file's measured size).
//!
//! PC/SC through `pcsc` (no `unsafe` here; the FFI is `pcsc-sys`'s), the PIV
//! commands the factor needs, and nothing else: SELECT, GET VERSION, GET
//! SERIAL, GET METADATA, VERIFY, GENERAL AUTHENTICATE, ATTEST and GET DATA for
//! the f9 certificate. Every exchange is logged with its timing; VERIFY's data
//! never is (its length only).
//!
//! **Serial pinning.** [`open_pinned`] is the ONLY way to a [`Token`]: each
//! reader is connected SHARED, SELECTs PIV and answers GET SERIAL; a reader
//! whose serial differs is disconnected at once (`LeaveCard`) and nothing else
//! is ever sent to it — no VERIFY, no write.

use std::time::Instant;

use pcsc::{Card, Context, Disposition, Protocols, Scope, ShareMode};
use serde_json::json;

use crate::log::Log;

pub const PIV_AID: &[u8] = &[0xa0, 0x00, 0x00, 0x03, 0x08];
pub const SLOT_9C: u8 = 0x9c;
pub const SLOT_PIN: u8 = 0x80;
pub const ALG_ECCP256: u8 = 0x11;

pub const SW_OK: u16 = 0x9000;

/// An R-APDU: data and status word.
pub struct Resp {
    pub data: Vec<u8>,
    pub sw: u16,
    /// Wall time of the whole exchange (GET RESPONSE chaining included), µs.
    pub us: u128,
    /// Set when no SW came back: the PC/SC error (or why nothing was sent).
    /// `sw` is then 0 and `us` the measured time until the error.
    pub err: Option<String>,
}

impl Resp {
    pub fn ok(&self) -> bool {
        self.sw == SW_OK
    }
}

pub fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        s.push_str(&format!("{x:02x}"));
    }
    s
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

/// Why no token was opened. The strings are the 7.2a failure each maps to.
#[derive(Debug)]
// The payloads are read through `Debug` (the transcripts' `detail`).
#[allow(dead_code)]
pub enum OpenError {
    /// `SCardEstablishContext` / `SCardListReaders` failed (no pcscd, polkit).
    SmartcardUnavailable(String),
    /// No reader holds the pinned serial.
    TokenAbsent,
    /// The reader holding a PIV token refused a shared connect.
    TokenBusy(String),
}

impl OpenError {
    pub fn failure(&self) -> &'static str {
        match self {
            Self::SmartcardUnavailable(_) => "smartcard_unavailable",
            Self::TokenAbsent => "token_absent",
            Self::TokenBusy(_) => "token_busy",
        }
    }
}

pub struct Token {
    pub card: Card,
    pub reader: String,
    pub serial: u32,
}

/// `pcsc::Error` by its variant name (the transcript's spelling).
pub fn err_name(e: pcsc::Error) -> String {
    format!("{e:?} (0x{:08x})", e as u32)
}

pub fn establish(log: &mut Log) -> Result<Context, OpenError> {
    let t = Instant::now();
    let ctx = Context::establish(Scope::User);
    log.event(
        "pcsc.establish",
        json!({"ok": ctx.is_ok(), "err": ctx.as_ref().err().map(|e| err_name(*e)), "us": t.elapsed().as_micros()}),
    );
    ctx.map_err(|e| OpenError::SmartcardUnavailable(err_name(e)))
}

/// Find the reader holding `serial`. Every reader's outcome is logged; a
/// non-matching token gets SELECT + GET SERIAL and nothing more.
pub fn open_pinned(ctx: &Context, serial: u32, log: &mut Log) -> Result<Token, OpenError> {
    let t = Instant::now();
    let readers = match ctx.list_readers_owned() {
        Ok(r) => r,
        Err(pcsc::Error::NoReadersAvailable) => Vec::new(),
        Err(e) => return Err(OpenError::SmartcardUnavailable(err_name(e))),
    };
    log.event(
        "pcsc.readers",
        json!({"readers": readers.iter().map(|r| r.to_string_lossy()).collect::<Vec<_>>(), "us": t.elapsed().as_micros()}),
    );
    let mut busy = None;
    for reader in readers {
        let name = reader.to_string_lossy().into_owned();
        let t = Instant::now();
        let card = match ctx.connect(&reader, ShareMode::Shared, Protocols::ANY) {
            Ok(c) => c,
            Err(e) => {
                log.event(
                    "pcsc.connect",
                    json!({"reader": name, "err": err_name(e), "us": t.elapsed().as_micros()}),
                );
                if e == pcsc::Error::SharingViolation {
                    busy = Some(format!("{name}: {}", err_name(e)));
                }
                continue;
            }
        };
        log.event(
            "pcsc.connect",
            json!({"reader": name, "ok": true, "us": t.elapsed().as_micros()}),
        );
        // A PC/SC error here (another client's transaction, a card reset)
        // means the reader is held, not that the token is absent: it is
        // remembered as busy. A non-9000 SELECT (no PIV applet) is a skip.
        let found = match select(&card, log) {
            Err(e) => {
                busy = Some(format!("{name}: SELECT {}", err_name(e)));
                None
            }
            Ok(r) if !r.ok() => None,
            Ok(_) => match get_serial(&card, log) {
                Err(e) => {
                    busy = Some(format!("{name}: GET SERIAL {}", err_name(e)));
                    None
                }
                Ok(s) => s,
            },
        };
        match found {
            Some(s) if s == serial => {
                log.event(
                    "pin.reader",
                    json!({"reader": name, "serial": s, "chosen": true}),
                );
                return Ok(Token {
                    card,
                    reader: name,
                    serial: s,
                });
            }
            other => {
                log.event(
                    "pin.reader",
                    json!({"reader": name, "serial": other, "chosen": false}),
                );
                let _ = card.disconnect(Disposition::LeaveCard);
            }
        }
    }
    Err(busy.map_or(OpenError::TokenAbsent, OpenError::TokenBusy))
}

/// Send one APDU (case 1–4, short), following `61xx` with GET RESPONSE. A
/// `&Card` so a caller holding a PC/SC transaction (which derefs to the card)
/// sends through it.
pub fn transmit(card: &Card, label: &str, apdu: &[u8], log: &mut Log) -> Result<Resp, pcsc::Error> {
    let t = Instant::now();
    let mut buf = vec![0u8; pcsc::MAX_BUFFER_SIZE_EXTENDED];
    let mut data = Vec::new();
    let mut cmd = apdu.to_vec();
    let mut exchanges = Vec::new();
    let sw = loop {
        let t1 = Instant::now();
        let r = match card.transmit(&cmd, &mut buf) {
            Ok(r) => r,
            Err(e) => {
                log.event(
                    "apdu",
                    json!({"label": label, "cmd": redact(&cmd), "err": err_name(e), "us": t.elapsed().as_micros()}),
                );
                return Err(e);
            }
        };
        let n = r.len();
        let sw = if n >= 2 {
            u16::from_be_bytes([r[n - 2], r[n - 1]])
        } else {
            0
        };
        data.extend_from_slice(&r[..n.saturating_sub(2)]);
        exchanges
            .push(json!({"cmd": redact(&cmd), "resp": hex(r), "us": t1.elapsed().as_micros()}));
        if sw >> 8 == 0x61 {
            cmd = vec![0x00, 0xc0, 0x00, 0x00, (sw & 0xff) as u8];
            continue;
        }
        break sw;
    };
    let us = t.elapsed().as_micros();
    log.event(
        "apdu",
        json!({"label": label, "sw": format!("{sw:04x}"), "us": us, "exchanges": exchanges}),
    );
    Ok(Resp {
        data,
        sw,
        us,
        err: None,
    })
}

pub fn select(card: &Card, log: &mut Log) -> Result<Resp, pcsc::Error> {
    let mut a = vec![0x00, 0xa4, 0x04, 0x00, PIV_AID.len() as u8];
    a.extend_from_slice(PIV_AID);
    a.push(0x00);
    transmit(card, "SELECT PIV", &a, log)
}

pub fn get_serial(card: &Card, log: &mut Log) -> Result<Option<u32>, pcsc::Error> {
    let r = transmit(card, "GET SERIAL", &[0x00, 0xf8, 0x00, 0x00, 0x00], log)?;
    Ok((r.ok() && r.data.len() == 4)
        .then(|| u32::from_be_bytes([r.data[0], r.data[1], r.data[2], r.data[3]])))
}

pub fn get_version(card: &Card, log: &mut Log) -> Result<Option<[u8; 3]>, pcsc::Error> {
    let r = transmit(card, "GET VERSION", &[0x00, 0xfd, 0x00, 0x00, 0x00], log)?;
    Ok((r.ok() && r.data.len() == 3).then(|| [r.data[0], r.data[1], r.data[2]]))
}

pub fn get_metadata(card: &Card, slot: u8, log: &mut Log) -> Result<Resp, pcsc::Error> {
    transmit(
        card,
        &format!("GET METADATA {slot:02x}"),
        &[0x00, 0xf7, 0x00, slot, 0x00],
        log,
    )
}

pub fn verify_pin(card: &Card, pin: &[u8], log: &mut Log) -> Result<Resp, pcsc::Error> {
    let mut a = vec![0x00, 0x20, 0x00, SLOT_PIN, 0x08];
    let mut padded = [0xffu8; 8];
    let n = pin.len().min(8);
    padded[..n].copy_from_slice(&pin[..n]);
    a.extend_from_slice(&padded);
    transmit(card, "VERIFY", &a, log)
}

/// GENERAL AUTHENTICATE, slot 9c, ECCP256, over a 32-byte digest. The card
/// blinks and waits for the touch inside this call.
pub fn sign_digest(card: &Card, digest: &[u8; 32], log: &mut Log) -> Result<Resp, pcsc::Error> {
    // 7C 24 { 82 00, 81 20 <digest> }
    let mut dyn_auth = vec![0x7c, 0x24, 0x82, 0x00, 0x81, 0x20];
    dyn_auth.extend_from_slice(digest);
    let mut a = vec![0x00, 0x87, ALG_ECCP256, SLOT_9C, dyn_auth.len() as u8];
    a.extend_from_slice(&dyn_auth);
    a.push(0x00);
    transmit(card, "GENERAL AUTHENTICATE 9c", &a, log)
}

pub fn attest(card: &Card, slot: u8, log: &mut Log) -> Result<Resp, pcsc::Error> {
    transmit(
        card,
        &format!("ATTEST {slot:02x}"),
        &[0x00, 0xf9, slot, 0x00, 0x00],
        log,
    )
}

/// GET DATA for the f9 attestation certificate's object (5FFF01).
pub fn get_f9_cert(card: &Card, log: &mut Log) -> Result<Resp, pcsc::Error> {
    transmit(
        card,
        "GET DATA 5fff01",
        &[
            0x00, 0xcb, 0x3f, 0xff, 0x05, 0x5c, 0x03, 0x5f, 0xff, 0x01, 0x00,
        ],
        log,
    )
}

impl Token {
    pub fn disconnect(self, log: &mut Log, how: Disposition) {
        let r = self.card.disconnect(how);
        log.event(
            "pcsc.disconnect",
            json!({"how": format!("{how:?}"), "ok": r.is_ok()}),
        );
    }
}

/// VERIFY's PIN never reaches a log: the command's header and the data's
/// length only.
fn redact(cmd: &[u8]) -> String {
    if cmd.len() > 5 && cmd[1] == 0x20 {
        format!("{}<{} bytes redacted>", hex(&cmd[..5]), cmd.len() - 5)
    } else {
        hex(cmd)
    }
}

/// One BER-TLV at the head of `b`: (tag, value, rest). Tags of one or two
/// bytes (the PIV objects need no more); lengths up to `82 xx xx`.
pub fn tlv(b: &[u8]) -> Option<(u32, &[u8], &[u8])> {
    let (mut tag, mut i) = (u32::from(*b.first()?), 1);
    if tag & 0x1f == 0x1f {
        tag = tag << 8 | u32::from(*b.get(1)?);
        i = 2;
        if tag & 0x80 != 0 {
            tag = tag << 8 | u32::from(*b.get(2)?);
            i = 3;
        }
    }
    let l0 = *b.get(i)?;
    let (len, hl) = match l0 {
        0x81 => (usize::from(*b.get(i + 1)?), 2),
        0x82 => (
            usize::from(*b.get(i + 1)?) << 8 | usize::from(*b.get(i + 2)?),
            3,
        ),
        n if n < 0x80 => (usize::from(n), 1),
        _ => return None,
    };
    let start = i + hl;
    let v = b.get(start..start + len)?;
    Some((tag, v, &b[start + len..]))
}

pub fn tlvs(mut b: &[u8]) -> Vec<(u32, Vec<u8>)> {
    let mut out = Vec::new();
    while let Some((t, v, rest)) = tlv(b) {
        out.push((t, v.to_vec()));
        b = rest;
    }
    out
}

/// GET METADATA for a key slot, decoded (Yubico's PIV extensions:
/// 01 algorithm, 02 PIN + touch policy, 03 origin, 04 public key).
#[derive(Debug, Default)]
pub struct KeyMetadata {
    pub algorithm: Option<u8>,
    pub pin_policy: Option<u8>,
    pub touch_policy: Option<u8>,
    /// 1 = generated on the token, 2 = imported.
    pub origin: Option<u8>,
    /// The uncompressed SEC1 point (tag 86 inside tag 04).
    pub public_key: Option<Vec<u8>>,
}

pub fn parse_key_metadata(data: &[u8]) -> KeyMetadata {
    let mut m = KeyMetadata::default();
    for (t, v) in tlvs(data) {
        match t {
            0x01 => m.algorithm = v.first().copied(),
            0x02 if v.len() == 2 => {
                m.pin_policy = Some(v[0]);
                m.touch_policy = Some(v[1]);
            }
            0x03 => m.origin = v.first().copied(),
            0x04 => {
                m.public_key = tlvs(&v)
                    .into_iter()
                    .find(|(t, _)| *t == 0x86)
                    .map(|(_, p)| p);
            }
            _ => {}
        }
    }
    m
}

/// PIN metadata (slot 80): tag 06 = (total, remaining) retries.
pub fn parse_pin_retries(data: &[u8]) -> Option<(u8, u8)> {
    tlvs(data)
        .into_iter()
        .find(|(t, _)| *t == 0x06)
        .and_then(|(_, v)| (v.len() == 2).then(|| (v[0], v[1])))
}

/// The DER signature inside GENERAL AUTHENTICATE's `7C { 82 <der> }`.
pub fn ga_signature(data: &[u8]) -> Option<Vec<u8>> {
    let (t, v, _) = tlv(data)?;
    if t != 0x7c {
        return None;
    }
    tlvs(v)
        .into_iter()
        .find(|(t, _)| *t == 0x82)
        .map(|(_, s)| s)
}

/// The certificate DER inside GET DATA's `53 { 70 <der> 71 .. }`.
pub fn cert_from_object(data: &[u8]) -> Option<Vec<u8>> {
    let (t, v, _) = tlv(data)?;
    if t != 0x53 {
        return None;
    }
    tlvs(v)
        .into_iter()
        .find(|(t, _)| *t == 0x70)
        .map(|(_, c)| c)
}
