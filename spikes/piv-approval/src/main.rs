// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `piv-spike` — the gortyn/7.0 harness. Every subcommand REFUSES to start
//! without `--serial <n>` (or `PROXENOS_PIV_SERIAL`); see README.md for the
//! arms. Nothing here writes a token: the destructive arms are
//! `destructive.sh`'s, pinned to 39070350 by a literal.

mod attest;
mod log;
mod piv;

use std::collections::BTreeMap;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use p256::ecdsa::Signature;
use pcsc::Disposition;
use proxenos_grants::approval::{ApprovalRequest, FactorPublicKey, SshSignApproval};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::log::Log;
use crate::piv::{hex, unhex};

const PROTOCOL: &str = "proxenos-approval/1";

/// The ONLY serial any VERIFY or GENERAL AUTHENTICATE is ever sent to: the
/// dedicated fixture key. The operator's keyring key (31781758) is read-only
/// in the spike and the dock nano is never VERIFYed, so every PIN or sign path
/// refuses every other serial by this literal (round-1 pre-check, MAJOR 2).
const SIGNING_SERIAL: u32 = 39070350;

fn signing_only(serial: u32) {
    if serial != SIGNING_SERIAL {
        die(&format!(
            "refusing: VERIFY / GENERAL AUTHENTICATE go to {SIGNING_SERIAL} ONLY (pinned {serial} is read-only here)"
        ));
    }
}

/// G1's fixed request inputs; the nonce varies per ask. A real ssh-ed25519
/// wire blob shape, so the vector is a plausible request.
const KEY_BLOB: &[u8] = &[
    0x00, 0x00, 0x00, 0x0b, b's', b's', b'h', b'-', b'e', b'd', b'2', b'5', b'5', b'1', b'9', 0x00,
    0x00, 0x00, 0x20, 0x5a, 0x5a, 0x5a, 0x5a, 0x5a, 0x5a, 0x5a, 0x5a, 0x5a, 0x5a, 0x5a, 0x5a, 0x5a,
    0x5a, 0x5a, 0x5a, 0x5a, 0x5a, 0x5a, 0x5a, 0x5a, 0x5a, 0x5a, 0x5a, 0x5a, 0x5a, 0x5a, 0x5a, 0x5a,
    0x5a, 0x5a, 0x5a,
];
const DATA: &[u8] = b"gortyn/7.0 G1: the bytes the ssh client asked the agent to sign";
const FLAGS: u32 = 0;
const GRANT_ID: &str = "g7-0-spike-grant";
const SANDBOX_ID: &str = "g7-0-spike-sandbox";
/// G1's nonce: 0x00..0x1f.
const G1_NONCE: [u8; 32] = {
    let mut n = [0u8; 32];
    let mut i = 0;
    while i < 32 {
        n[i] = i as u8;
        i += 1;
    }
    n
};

fn request(nonce: &[u8; 32]) -> ApprovalRequest {
    ApprovalRequest::ssh_sign(
        nonce,
        &SshSignApproval {
            key_blob: KEY_BLOB,
            data: DATA,
            flags: FLAGS,
            grant_id: GRANT_ID,
            sandbox_id: SANDBOX_ID,
        },
    )
}

fn request_inputs(nonce: &[u8; 32]) -> Value {
    json!({"nonce_hex": hex(nonce), "key_blob_hex": hex(KEY_BLOB), "data_hex": hex(DATA), "flags": FLAGS,
           "grant_id": GRANT_ID, "sandbox_id": SANDBOX_ID})
}

// ---------------------------------------------------------------- arguments

struct Args {
    opts: BTreeMap<String, String>,
    flags: Vec<String>,
    /// After `--`: the helper's argv (`parent`).
    tail: Vec<String>,
}

impl Args {
    fn parse(v: &[String]) -> Self {
        let (mut opts, mut flags, mut tail) = (BTreeMap::new(), Vec::new(), Vec::new());
        let mut i = 0;
        while i < v.len() {
            let a = &v[i];
            if a == "--" {
                tail = v[i + 1..].to_vec();
                break;
            }
            if let Some(k) = a.strip_prefix("--") {
                if v.get(i + 1).is_some_and(|n| !n.starts_with("--")) {
                    opts.insert(k.to_owned(), v[i + 1].clone());
                    i += 2;
                    continue;
                }
                flags.push(k.to_owned());
            }
            i += 1;
        }
        Self { opts, flags, tail }
    }
    fn get(&self, k: &str) -> Option<&str> {
        self.opts.get(k).map(String::as_str)
    }
    fn req(&self, k: &str) -> &str {
        self.get(k)
            .unwrap_or_else(|| die(&format!("--{k} is required")))
    }
    fn flag(&self, k: &str) -> bool {
        self.flags.iter().any(|f| f == k)
    }
    fn num(&self, k: &str, default: u64) -> u64 {
        self.get(k).map_or(default, |v| {
            v.parse()
                .unwrap_or_else(|_| die(&format!("--{k}: not a number")))
        })
    }
}

fn die(msg: &str) -> ! {
    eprintln!("piv-spike: {msg}");
    std::process::exit(64)
}

/// The pinned serial(s): `--serial`, else `PROXENOS_PIV_SERIAL`; no default,
/// ever. A comma list only where the subcommand says so (`parent`).
fn serials(a: &Args, many: bool) -> Vec<u32> {
    let raw = a
        .get("serial")
        .map(str::to_owned)
        .or_else(|| std::env::var("PROXENOS_PIV_SERIAL").ok())
        .unwrap_or_else(|| die("refusing to start: no --serial (or PROXENOS_PIV_SERIAL); every token touch is serial-pinned"));
    let v: Vec<u32> = raw
        .split(',')
        .map(|s| {
            s.trim()
                .parse()
                .unwrap_or_else(|_| die(&format!("--serial {s:?} is not a serial number")))
        })
        .collect();
    if v.is_empty() || (!many && v.len() != 1) {
        die("--serial takes exactly one serial here");
    }
    v
}

/// The PIN for an automated arm: a 0600 file (the fixture key's factory PIN).
/// Never logged. Unix-only check; the spike runs on macOS and Linux.
fn pin_from_file(path: &str) -> Vec<u8> {
    use std::os::unix::fs::PermissionsExt as _;
    let meta = std::fs::metadata(path).unwrap_or_else(|e| die(&format!("--pin-file {path}: {e}")));
    if meta.permissions().mode() & 0o077 != 0 {
        die("--pin-file must be mode 0600");
    }
    let mut s = String::new();
    std::fs::File::open(path)
        .and_then(|mut f| f.read_to_string(&mut s))
        .unwrap_or_else(|e| die(&format!("{e}")));
    let pin = s.trim_end_matches(['\n', '\r']).as_bytes().to_vec();
    // Digits only: a stray byte (a trailing space) would be VERIFYed as part
    // of the PIN and spend a retry.
    if !(6..=8).contains(&pin.len()) || !pin.iter().all(u8::is_ascii_digit) {
        die("--pin-file: the PIN must be 6-8 ASCII digits and nothing else");
    }
    pin
}

/// The askpass convention: the program gets the prompt as argv[1] and prints
/// the secret on stdout. `None` = cancelled (non-zero exit).
fn pin_from_askpass(program: &str, prompt: &str, log: &mut Log) -> Option<Vec<u8>> {
    let t = Instant::now();
    let out = Command::new(program)
        .arg(prompt)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    let ok = out.as_ref().is_ok_and(|o| o.status.success());
    log.event(
        "askpass",
        json!({"program": program, "ok": ok, "status": out.as_ref().ok().map(|o| o.status.to_string()),
               "err": out.as_ref().err().map(|e| e.to_string()), "us": t.elapsed().as_micros()}),
    );
    let o = out.ok().filter(|o| o.status.success())?;
    let mut pin = o.stdout;
    while pin.last().is_some_and(|b| *b == b'\n' || *b == b'\r') {
        pin.pop();
    }
    Some(pin)
}

fn enrolled_key(path: &str) -> (u32, Vec<u8>) {
    let v: Value = serde_json::from_str(
        &std::fs::read_to_string(path).unwrap_or_else(|e| die(&format!("{path}: {e}"))),
    )
    .unwrap_or_else(|e| die(&format!("{path}: {e}")));
    let key = v["public_key_sec1_hex"]
        .as_str()
        .and_then(unhex)
        .unwrap_or_else(|| die("enrolled: no public key"));
    let serial = v["yubikey_piv"]["serial"]
        .as_u64()
        .unwrap_or_else(|| die("enrolled: no serial")) as u32;
    (serial, key)
}

// -------------------------------------------------------------- signatures

/// DER → (raw r‖s as the token produced it, low-S r‖s, was-high).
fn rs_from_der(der: &[u8]) -> Option<([u8; 64], [u8; 64], bool)> {
    let sig = Signature::from_der(der).ok()?;
    let raw: [u8; 64] = sig.to_bytes().into();
    let (low, high) = match sig.normalize_s() {
        Some(n) => (n, true),
        None => (sig, false),
    };
    Some((raw, low.to_bytes().into(), high))
}

/// s' = n − s: the high-S twin of a low-S signature (G8's splice).
fn high_s_twin(low: &[u8; 64]) -> [u8; 64] {
    let sig = Signature::from_slice(low).expect("a valid signature");
    let (r, s) = sig.split_scalars();
    let twin = Signature::from_scalars(r.to_bytes(), (-*s).to_bytes()).expect("nonzero");
    twin.to_bytes().into()
}

fn verify(pubkey: &[u8], req: &ApprovalRequest, rs: &[u8]) -> Value {
    match FactorPublicKey::from_sec1(pubkey) {
        Ok(k) => json!(k.verify(req, rs)),
        Err(e) => json!(format!("bad key: {e}")),
    }
}

// ----------------------------------------------------------------- commands

fn open(serial: u32, log: &mut Log) -> (pcsc::Context, piv::Token) {
    let ctx = piv::establish(log).unwrap_or_else(|e| {
        println!(
            "{}",
            json!({"failed": e.failure(), "detail": format!("{e:?}")})
        );
        std::process::exit(2)
    });
    let tok = piv::open_pinned(&ctx, serial, log).unwrap_or_else(|e| {
        println!(
            "{}",
            json!({"failed": e.failure(), "detail": format!("{e:?}")})
        );
        std::process::exit(2)
    });
    (ctx, tok)
}

/// `info`: everything readable without a PIN — version, serial, the 9c and PIN
/// metadata, ATTEST 9c, the f9 certificate, and the decode's agreement.
fn cmd_info(a: &Args) {
    let serial = serials(a, false)[0];
    let mut log = Log::open(a.get("log"), a.flag("echo"));
    let (_ctx, tok) = open(serial, &mut log);
    let c = &tok.card;
    let version = piv::get_version(c, &mut log).ok().flatten();
    let gs = piv::get_serial(c, &mut log).ok().flatten();
    let md = piv::get_metadata(c, piv::SLOT_9C, &mut log).ok();
    let m = md
        .as_ref()
        .filter(|r| r.ok())
        .map(|r| piv::parse_key_metadata(&r.data));
    let pin_md = piv::get_metadata(c, piv::SLOT_PIN, &mut log).ok();
    let puk_md = piv::get_metadata(c, 0x81, &mut log).ok();
    let att = piv::attest(c, piv::SLOT_9C, &mut log).ok();
    let f9 = piv::get_f9_cert(c, &mut log).ok();
    let f9_der = f9
        .as_ref()
        .filter(|r| r.ok())
        .and_then(|r| piv::cert_from_object(&r.data));
    let leaf_der = att.as_ref().filter(|r| r.ok()).map(|r| r.data.clone());
    let leaf = leaf_der.as_deref().map(attest::decode);
    let f9d = f9_der.as_deref().map(attest::decode);

    // G5's agreement: each decoded value against its APDU twin.
    // true / false only when BOTH sides were read; a missing side is
    // "missing" (itself a G5 failure), never a vacuous `None == None`.
    fn both<T: PartialEq>(a: Option<T>, b: Option<T>) -> Value {
        match (a, b) {
            (Some(a), Some(b)) => json!(a == b),
            (a, b) => json!(format!(
                "missing: decoded {}, apdu {}",
                a.is_some(),
                b.is_some()
            )),
        }
    }
    let agree = match (&leaf, &m) {
        (Some(Ok(l)), Some(m)) => json!({
            "serial": both(l.serial, gs),
            "firmware": both(l.firmware.as_deref(), version.as_ref().map(|v| &v[..])),
            "policy": both(l.policy.clone(), m.pin_policy.zip(m.touch_policy).map(|(p, t)| vec![p, t])),
            "public_key": both(Some(&l.public_key), m.public_key.as_ref()),
            "subject_cn": both(l.subject_cn.as_deref(), Some("YubiKey PIV Attestation 9c")),
        }),
        _ => Value::Null,
    };
    let f9_is_issuer = match (&leaf, &f9d) {
        (Some(Ok(l)), Some(Ok(f))) => json!(l.issuer_der == f.subject_der),
        _ => Value::Null,
    };
    let out = json!({
        "serial_pinned": serial, "serial_chosen": tok.serial, "reader": tok.reader,
        "version": version.map(|v| format!("{}.{}.{}", v[0], v[1], v[2])),
        "get_serial": gs,
        "metadata_9c": md.as_ref().map(|r| json!({"sw": format!("{:04x}", r.sw), "hex": hex(&r.data)})),
        "metadata_9c_decoded": m.as_ref().map(|m| json!({"algorithm": m.algorithm, "pin_policy": m.pin_policy,
            "touch_policy": m.touch_policy, "origin": m.origin, "public_key_hex": m.public_key.as_deref().map(hex)})),
        "pin_metadata": pin_md.as_ref().map(|r| json!({"sw": format!("{:04x}", r.sw), "hex": hex(&r.data),
            "retries": piv::parse_pin_retries(&r.data)})),
        "puk_metadata": puk_md.as_ref().map(|r| json!({"sw": format!("{:04x}", r.sw), "retries": piv::parse_pin_retries(&r.data)})),
        "attest_9c": att.as_ref().map(|r| json!({"sw": format!("{:04x}", r.sw), "der_hex": r.ok().then(|| hex(&r.data)),
            "us": r.us})),
        "attest_9c_decoded": leaf.as_ref().map(|d| d.as_ref().map(attest::Decoded::to_json).unwrap_or_else(|e| json!({"error": e}))),
        "f9_cert": f9.as_ref().map(|r| json!({"sw": format!("{:04x}", r.sw), "der_hex": f9_der.as_deref().map(hex)})),
        "f9_decoded": f9d.as_ref().map(|d| d.as_ref().map(attest::Decoded::to_json).unwrap_or_else(|e| json!({"error": e}))),
        "agreement": agree,
        "f9_subject_is_leaf_issuer": f9_is_issuer,
    });
    if let Some(dir) = a.get("der-dir") {
        if let Some(d) = &leaf_der {
            std::fs::write(Path::new(dir).join(format!("attest-9c-{serial}.der")), d).ok();
        }
        if let Some(d) = &f9_der {
            std::fs::write(Path::new(dir).join(format!("f9-{serial}.der")), d).ok();
        }
    }
    log.event("info", out.clone());
    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    tok.disconnect(&mut log, Disposition::LeaveCard);
}

/// VERIFY + GENERAL AUTHENTICATE inside ONE PC/SC transaction (so no other
/// client's SELECT can land between them and drop the PIN status). A failed
/// transaction is returned, not fatal: the helper must still answer `failed`.
fn sign_once(
    tok: &mut piv::Token,
    pin: Option<&[u8]>,
    digest: &[u8; 32],
    log: &mut Log,
) -> Result<(Option<u16>, piv::Resp), pcsc::Error> {
    // The chokepoint: the only caller of VERIFY and GENERAL AUTHENTICATE.
    signing_only(tok.serial);
    let tx = tok.card.transaction().inspect_err(|e| {
        log.event("pcsc.transaction", json!({"err": piv::err_name(*e)}));
    })?;
    // sw 0 = no status word came back (the raw `apdu` line has the error).
    let v = pin.map(|p| piv::verify_pin(&tx, p, log).map(|r| r.sw).unwrap_or(0));
    let r = match v {
        Some(sw) if sw != piv::SW_OK => piv::Resp {
            data: vec![],
            sw: 0,
            us: 0,
            err: Some(format!("not sent: VERIFY answered {sw:04x}")),
        },
        _ => {
            // A GA that ends in a PC/SC error (not an SW) keeps its measured
            // time and the error: G2's question is exactly what comes back.
            let t = Instant::now();
            piv::sign_digest(&tx, digest, log).unwrap_or_else(|e| piv::Resp {
                data: vec![],
                sw: 0,
                us: t.elapsed().as_micros(),
                err: Some(piv::err_name(e)),
            })
        }
    };
    let _ = tx.end(Disposition::LeaveCard);
    Ok((v, r))
}

/// `sign_once` for the interactive arms, where a failed transaction ends the run.
fn sign_or_die(
    tok: &mut piv::Token,
    pin: Option<&[u8]>,
    digest: &[u8; 32],
    log: &mut Log,
) -> (Option<u16>, piv::Resp) {
    sign_once(tok, pin, digest, log)
        .unwrap_or_else(|e| die(&format!("transaction: {}", piv::err_name(e))))
}

/// G1: the exact request bytes → SHA-256 → GENERAL AUTHENTICATE 9c → DER →
/// r‖s → low-S → `FactorPublicKey::verify`. Prints the vector.
fn cmd_g1(a: &Args) {
    let serial = serials(a, false)[0];
    signing_only(serial);
    let pin = pin_from_file(a.req("pin-file"));
    let mut log = Log::open(a.get("log"), a.flag("echo"));
    let (_ctx, mut tok) = open(serial, &mut log);
    let m = piv::get_metadata(&tok.card, piv::SLOT_9C, &mut log)
        .ok()
        .filter(piv::Resp::ok)
        .map(|r| piv::parse_key_metadata(&r.data));
    let pubkey = m
        .as_ref()
        .and_then(|m| m.public_key.clone())
        .unwrap_or_else(|| die("no 9c public key"));
    let req = request(&G1_NONCE);
    let digest: [u8; 32] = Sha256::digest(req.as_bytes()).into();
    eprintln!(">>> TOUCH the key when it blinks");
    let (vsw, r) = sign_or_die(&mut tok, Some(&pin), &digest, &mut log);
    let der = piv::ga_signature(&r.data);
    let parsed = der.as_deref().and_then(rs_from_der);
    let out = json!({
        "gate": "G1", "serial": serial, "reader": tok.reader,
        "request": request_inputs(&G1_NONCE),
        "request_hex": hex(req.as_bytes()),
        "digest_hex": hex(&digest),
        "public_key_sec1_hex": hex(&pubkey),
        "metadata": m.as_ref().map(|m| json!({"pin_policy": m.pin_policy, "touch_policy": m.touch_policy, "origin": m.origin})),
        "verify_sw": vsw.map(|s| format!("{s:04x}")),
        "ga_sw": format!("{:04x}", r.sw), "ga_us": r.us, "ga_err": r.err,
        "signature_der_hex": der.as_deref().map(hex),
        "signature_raw_rs_hex": parsed.map(|p| hex(&p.0)),
        "token_emitted_high_s": parsed.map(|p| p.2),
        "signature_low_s_rs_hex": parsed.map(|p| hex(&p.1)),
        "factor_public_key_verify": parsed.map(|p| verify(&pubkey, &req, &p.1)),
        "verify_high_s_twin": parsed.map(|p| verify(&pubkey, &req, &high_s_twin(&p.1))),
        "high_s_twin_hex": parsed.map(|p| hex(&high_s_twin(&p.1))),
    });
    log.event("g1", out.clone());
    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    tok.disconnect(&mut log, Disposition::LeaveCard);
}

/// G2: the touch window. `--arm reissue`: VERIFY, GA (withheld), GA again
/// WITHOUT a VERIFY, then VERIFY + GA (touch). `--arm loop --deadline-s D`:
/// VERIFY + GA repeated until D elapses (touch withheld unless the card says
/// otherwise); then the card's state in this connection and a fresh one.
fn cmd_g2(a: &Args) {
    let serial = serials(a, false)[0];
    signing_only(serial);
    let pin = pin_from_file(a.req("pin-file"));
    let arm = a.req("arm").to_owned();
    let mut log = Log::open(a.get("log"), true);
    let (ctx, mut tok) = open(serial, &mut log);
    let digest: [u8; 32] = Sha256::digest(request(&G1_NONCE).as_bytes()).into();
    let t0 = Instant::now();
    let mut steps = Vec::new();
    let step = |name: &str,
                vsw: Option<u16>,
                r: &piv::Resp,
                t0: &Instant,
                steps: &mut Vec<Value>| {
        let v = json!({"step": name, "verify_sw": vsw.map(|s| format!("{s:04x}")), "ga_sw": format!("{:04x}", r.sw), "ga_err": r.err,
                       "ga_ms": r.us / 1000, "at_ms": t0.elapsed().as_millis(), "signed": r.ok()});
        eprintln!("{v}");
        steps.push(v);
    };
    match arm.as_str() {
        "reissue" => {
            let (v, r) = sign_or_die(&mut tok, Some(&pin), &digest, &mut log);
            step("1: VERIFY + GA (touch withheld)", v, &r, &t0, &mut steps);
            // A refused VERIFY ends the arm: step 3 would spend another retry.
            if v == Some(piv::SW_OK) {
                let (v, r) = sign_or_die(&mut tok, None, &digest, &mut log);
                step("2: GA again, NO VERIFY", v, &r, &t0, &mut steps);
                if !r.ok() {
                    let (v, r) = sign_or_die(&mut tok, Some(&pin), &digest, &mut log);
                    step("3: VERIFY + GA", v, &r, &t0, &mut steps);
                }
            }
        }
        "loop" => {
            let deadline = Duration::from_secs(a.num("deadline-s", 15));
            let mut i = 0;
            while t0.elapsed() < deadline {
                i += 1;
                let (v, r) = sign_or_die(&mut tok, Some(&pin), &digest, &mut log);
                step(&format!("iter {i}: VERIFY + GA"), v, &r, &t0, &mut steps);
                // A refused VERIFY spends a retry and returns at once: looping
                // on it would block the PIN within milliseconds.
                if r.ok() || v != Some(piv::SW_OK) {
                    break;
                }
            }
        }
        _ => die("--arm reissue|loop"),
    }
    // The card's state after the abandoned/expired asks.
    let same = piv::get_serial(&tok.card, &mut log).ok().flatten();
    let pin_after = piv::get_metadata(&tok.card, piv::SLOT_PIN, &mut log)
        .ok()
        .and_then(|r| piv::parse_pin_retries(&r.data));
    tok.disconnect(&mut log, Disposition::LeaveCard);
    let t = Instant::now();
    let fresh = piv::open_pinned(&ctx, serial, &mut log).map(|t2| {
        let s = piv::get_serial(&t2.card, &mut log).ok().flatten();
        t2.disconnect(&mut log, Disposition::LeaveCard);
        s
    });
    let out = json!({"gate": "G2", "arm": arm, "serial": serial, "steps": steps,
        "after": {"same_connection_get_serial": same, "pin_retries_after": pin_after,
                  "fresh_connection": format!("{fresh:?}"), "fresh_ms": t.elapsed().as_millis()}});
    log.event("g2", out.clone());
    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
}

/// G12 (gortyn/7.2b): right after CryptoTokenKit's −3/6982 on the Mac
/// (`piv-spike-ctk sign`, the PIN entered and the touch withheld), is the card
/// still PIN-verified for a raw GENERAL AUTHENTICATE? NOTHING here VERIFYs: a
/// GA that blinks and signs on the touch means yes; an immediate 6982 means
/// no. `--arm select`: the product's path, `open_pinned` (SELECT PIV + GET
/// SERIAL), then GA. `--arm noselect`: each Yubico reader asked GET SERIAL with
/// NO SELECT (CryptoTokenKit's applet state as it left it); on the pinned
/// serial, GA. A serial that does not answer there ends the arm with no GA.
/// The GA's digest is the request for `--nonce-hex` (the CTK call's own), and
/// the signature is verified against the 9c key GET METADATA reads.
fn cmd_g12(a: &Args) {
    let serial = serials(a, false)[0];
    signing_only(serial);
    let arm = a.req("arm").to_owned();
    let nonce: [u8; 32] = a
        .get("nonce-hex")
        .and_then(unhex)
        .and_then(|v| v.try_into().ok())
        .unwrap_or_else(|| die("--nonce-hex <64 hex>: the CTK call's request"));
    let mut log = Log::open(a.get("log"), true);
    let t0 = Instant::now();
    let ctx = piv::establish(&mut log).unwrap_or_else(|e| die(&format!("{e:?}")));
    let mut tok = match arm.as_str() {
        "select" => {
            piv::open_pinned(&ctx, serial, &mut log).unwrap_or_else(|e| die(&format!("{e:?}")))
        }
        "noselect" => {
            let readers = ctx.list_readers_owned().unwrap_or_default();
            let mut found = None;
            for reader in readers
                .iter()
                .filter(|r| r.to_bytes().starts_with(b"Yubico YubiKey"))
            {
                let Ok(card) = ctx.connect(reader, pcsc::ShareMode::Shared, pcsc::Protocols::ANY)
                else {
                    continue;
                };
                // GET SERIAL with no SELECT: it answers only if CryptoTokenKit
                // left the PIV applet selected.
                match piv::get_serial(&card, &mut log) {
                    Ok(Some(s)) if s == serial => {
                        found = Some(piv::Token {
                            card,
                            reader: reader.to_string_lossy().into_owned(),
                            serial: s,
                        });
                        break;
                    }
                    other => {
                        log.event("g12.noselect.skip", json!({"reader": reader.to_string_lossy(), "get_serial": format!("{other:?}")}));
                        let _ = card.disconnect(Disposition::LeaveCard);
                    }
                }
            }
            found.unwrap_or_else(|| {
                let out = json!({"gate": "G12", "arm": arm, "result": "no reader answered GET SERIAL without SELECT: no GA sent", "at_ms": t0.elapsed().as_millis()});
                println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
                std::process::exit(0)
            })
        }
        _ => die("--arm select|noselect"),
    };
    let opened_ms = t0.elapsed().as_millis();
    let req = request(&nonce);
    let digest: [u8; 32] = Sha256::digest(req.as_bytes()).into();
    eprintln!(">>> G12 {arm}: if the key BLINKS, touch it");
    let (_, r) = sign_or_die(&mut tok, None, &digest, &mut log);
    let der = piv::ga_signature(&r.data);
    let parsed = der.as_deref().and_then(rs_from_der);
    let pubkey = piv::get_metadata(&tok.card, piv::SLOT_9C, &mut log)
        .ok()
        .filter(piv::Resp::ok)
        .and_then(|m| piv::parse_key_metadata(&m.data).public_key);
    let pin_after = piv::get_metadata(&tok.card, piv::SLOT_PIN, &mut log)
        .ok()
        .and_then(|r| piv::parse_pin_retries(&r.data));
    tok.disconnect(&mut log, Disposition::LeaveCard);
    let out = json!({
        "gate": "G12", "arm": arm, "serial": serial, "opened_ms": opened_ms,
        "ga_sw": format!("{:04x}", r.sw), "ga_ms": r.us / 1000, "ga_err": r.err,
        "signed": r.ok(),
        "factor_public_key_verify": match (&pubkey, parsed) {
            (Some(k), Some(p)) => verify(k, &req, &p.1),
            _ => json!(null),
        },
        "pin_retries_after": pin_after,
        "verdict": if r.ok() { "PIN-verified state survived: a raw GA signed with no VERIFY" } else { "no signature: see ga_sw" },
    });
    log.event("g12", out.clone());
    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
}

/// The Linux helper's shape, speaking `proxenos-approval/1` (runner.rs:7-17):
/// readiness BEFORE the request, nothing spent on a fault there.
fn cmd_helper(a: &Args) {
    let serial = serials(a, false)[0];
    let mut log = Log::open(a.get("log"), false);
    let say = |l: &str| {
        let mut o = std::io::stdout().lock();
        let _ = writeln!(o, "{l}");
        let _ = o.flush();
    };
    let fail = |log: &mut Log, k: &str| -> ! {
        log.event("helper.failed", json!({"kind": k}));
        say(&format!("failed {k}"));
        std::process::exit(0)
    };
    say(PROTOCOL);
    let (file_serial, enrolled) = enrolled_key(a.req("enrolled"));
    if file_serial != serial {
        fail(&mut log, "helper_unavailable");
    }
    let askpass = a.get("askpass").map(str::to_owned);
    let pin_file = a.get("pin-file").map(pin_from_file);
    if askpass.is_none() && pin_file.is_none() {
        fail(&mut log, "pin_required");
    }
    if askpass.as_ref().is_some_and(|p| !Path::new(p).exists()) {
        fail(&mut log, "pin_required");
    }
    let ctx = piv::establish(&mut log).unwrap_or_else(|e| fail(&mut log, e.failure()));
    let mut tok =
        piv::open_pinned(&ctx, serial, &mut log).unwrap_or_else(|e| fail(&mut log, e.failure()));
    let m = piv::get_metadata(&tok.card, piv::SLOT_9C, &mut log)
        .ok()
        .filter(piv::Resp::ok)
        .map(|r| piv::parse_key_metadata(&r.data));
    if m.as_ref().and_then(|m| m.public_key.as_ref()) != Some(&enrolled) {
        fail(&mut log, "key_invalidated");
    }
    let retries = piv::get_metadata(&tok.card, piv::SLOT_PIN, &mut log)
        .ok()
        .and_then(|r| piv::parse_pin_retries(&r.data));
    if retries.is_some_and(|(_, left)| left == 0) {
        fail(&mut log, "pin_blocked");
    }
    log.event("helper.ready", json!({"retries": retries}));
    say("ready");

    let mut lines = std::io::stdin().lock().lines();
    let req_hex = lines.next().and_then(Result::ok).unwrap_or_default();
    let sheet = lines.next().and_then(Result::ok).unwrap_or_default();
    let Some(req) = unhex(&req_hex).filter(|r| !r.is_empty() && r.len() <= 1024) else {
        fail(&mut log, "helper_unavailable")
    };
    if sheet.is_empty() || sheet.len() > 2048 {
        fail(&mut log, "helper_unavailable");
    }
    if serial != SIGNING_SERIAL {
        // G6 measures readiness on the keyring key; it never gets a VERIFY.
        log.event(
            "helper.refused",
            json!({"serial": serial, "why": "read-only serial: no VERIFY, no sign"}),
        );
        fail(&mut log, "helper_unavailable");
    }
    let pin = match (&askpass, pin_file) {
        (Some(p), _) => match pin_from_askpass(p, &format!("{sheet} — YubiKey PIN:"), &mut log) {
            Some(pin) => pin,
            None => {
                say("declined");
                std::process::exit(0)
            }
        },
        (None, Some(p)) => p,
        (None, None) => unreachable!(),
    };
    // A PIV PIN is 6-8 bytes; anything else would spend a retry (and VERIFY
    // pads/truncates to 8, so a longer entry is not even what was typed).
    if !(6..=8).contains(&pin.len()) {
        fail(&mut log, "pin_wrong");
    }
    let digest: [u8; 32] = Sha256::digest(&req).into();
    let reissue = a.flag("reissue");
    let mut attempt = 0;
    loop {
        attempt += 1;
        let Ok((vsw, r)) = sign_once(&mut tok, Some(&pin), &digest, &mut log) else {
            fail(&mut log, "token_busy")
        };
        match vsw {
            // 63C0: the refused PIN spent the last retry; the PIN is now blocked.
            Some(0x63c0 | 0x6983) => fail(&mut log, "pin_blocked"),
            Some(sw) if sw >> 4 == 0x63c => fail(&mut log, "pin_wrong"),
            // Any other refused VERIFY (or a dead transmit, sw 0): reissuing
            // would spin on the same answer forever.
            Some(sw) if sw != piv::SW_OK => fail(&mut log, "helper_unavailable"),
            _ => {}
        }
        if let Some((raw, low, high)) = piv::ga_signature(&r.data).as_deref().and_then(rs_from_der)
        {
            log.event(
                "helper.signed",
                json!({"attempt": attempt, "raw_rs_hex": hex(&raw), "high_s": high,
                                               "ga_ms": r.us / 1000}),
            );
            say(&format!("ok {}", hex(&low)));
            std::process::exit(0)
        }
        log.event("helper.ga_failed", json!({"attempt": attempt, "verify_sw": vsw.map(|s| format!("{s:04x}")),
                                             "ga_sw": format!("{:04x}", r.sw), "ga_ms": r.us / 1000, "ga_err": r.err}));
        if !reissue {
            fail(&mut log, "helper_unavailable");
        }
    }
}

/// A line reader with a deadline (the runner's shape, std-only).
fn line_reader(child: &mut Child) -> mpsc::Receiver<(Instant, String)> {
    let (tx, rx) = mpsc::channel();
    let out = child.stdout.take().expect("piped");
    std::thread::spawn(move || {
        for l in BufReader::new(out).lines() {
            let Ok(l) = l else { break };
            if tx.send((Instant::now(), l)).is_err() {
                break;
            }
        }
    });
    rx
}

/// proxd's twin: spawn the helper (the argv after `--`), read the version and
/// readiness, hand it the request + sheet, read the answer, verify. With
/// `--enrolled-dir`, the candidates are `yubikey_piv-<serial>-9c.json` in
/// FILE-NAME order (G6), restricted to `--serial`'s list; the first `ready`
/// answers, a pre-`ready` failure falls through. One deadline from the first
/// spawn. Writes one JSON line per ask to `--out` (the replay vectors).
fn cmd_parent(a: &Args) {
    let allowed = serials(a, true);
    if a.tail.is_empty() {
        die("parent: the helper argv goes after `--`");
    }
    let mut files: Vec<String> = match (a.get("enrolled"), a.get("enrolled-dir")) {
        (Some(f), None) => vec![f.to_owned()],
        (None, Some(d)) => {
            let mut v: Vec<String> = std::fs::read_dir(d)
                .unwrap_or_else(|e| die(&format!("{d}: {e}")))
                .filter_map(|e| e.ok().map(|e| e.path().to_string_lossy().into_owned()))
                .filter(|p| {
                    let n = Path::new(p)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    n.starts_with("yubikey_piv-") && n.ends_with("-9c.json")
                })
                .collect();
            v.sort_by_key(|p| Path::new(p).file_name().map(|n| n.to_owned()));
            v
        }
        _ => die("parent: exactly one of --enrolled / --enrolled-dir"),
    };
    files.retain(|f| allowed.contains(&enrolled_key(f).0));
    if files.is_empty() {
        die("parent: no enrollment file for an allowed serial");
    }
    let n = a.num("n", 1);
    let deadline = Duration::from_millis(a.num("deadline-ms", 60_000));
    let kill_after = a
        .get("kill-after-ms")
        .map(|_| Duration::from_millis(a.num("kill-after-ms", 0)));
    let sheet = a
        .get("sheet")
        .unwrap_or("sign in to github.com as \"git\" for sandbox \"g7-0-spike\" (spike)")
        .to_owned();
    let mut outf = a.get("out").map(|p| {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(p)
            .expect("--out")
    });
    let run = format!(
        "{:x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    for i in 0..n {
        let nonce: [u8; 32] = Sha256::digest(format!("piv-spike {run} {i}")).into();
        let req = request(&nonce);
        let t0 = Instant::now();
        let mut tries = Vec::new();
        let mut answer = json!(null);
        for f in &files {
            let (fs, pubkey) = enrolled_key(f);
            let mut argv = a.tail.clone();
            argv.extend([
                "--serial".into(),
                fs.to_string(),
                "--enrolled".into(),
                f.clone(),
            ]);
            let mut child = Command::new(&argv[0])
                .args(&argv[1..])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap_or_else(|e| die(&format!("spawn {}: {e}", argv[0])));
            let t_spawn = t0.elapsed();
            let rx = line_reader(&mut child);
            let next = |rx: &mpsc::Receiver<(Instant, String)>| {
                rx.recv_timeout(deadline.saturating_sub(t0.elapsed())).ok()
            };
            let version = next(&rx);
            let readiness = next(&rx);
            let ms =
                |t: Option<&(Instant, String)>| t.map(|(t, _)| t.duration_since(t0).as_millis());
            let mut rec = json!({"file": f, "serial": fs, "spawn_ms": t_spawn.as_millis(),
                "version": version.as_ref().map(|v| v.1.clone()), "version_ms": ms(version.as_ref()),
                "readiness": readiness.as_ref().map(|v| v.1.clone()), "ready_ms": ms(readiness.as_ref())});
            if readiness.as_ref().map(|r| r.1.as_str()) != Some("ready") {
                let _ = child.kill();
                let _ = child.wait();
                tries.push(rec);
                continue; // a pre-`ready` failure: nothing spent, the next candidate
            }
            if a.flag("stop-after-ready") {
                drop(child.stdin.take());
                let _ = child.kill();
                let _ = child.wait();
                rec["stopped_after_ready"] = json!(true);
                tries.push(rec);
                answer = json!({"answered_ready": fs});
                break;
            }
            let t_req = t0.elapsed();
            if let Some(mut stdin) = child.stdin.take() {
                let _ = writeln!(stdin, "{}\n{}", hex(req.as_bytes()), sheet);
            }
            let got = rx.recv_timeout(match kill_after {
                Some(k) => k,
                None => deadline.saturating_sub(t0.elapsed()),
            });
            let timed_out = matches!(got, Err(mpsc::RecvTimeoutError::Timeout));
            let helper_eof = matches!(got, Err(mpsc::RecvTimeoutError::Disconnected));
            if kill_after.is_some() && timed_out {
                let _ = child.kill();
                rec["killed_at_ms"] = json!(t0.elapsed().as_millis());
            }
            let ans = got.ok();
            if ans.is_none() {
                let _ = child.kill();
            }
            let status = child.wait().ok().map(|s| s.to_string());
            let line = ans.as_ref().map(|v| v.1.clone());
            let verified = line
                .as_deref()
                .and_then(|l| l.strip_prefix("ok "))
                .and_then(unhex)
                .map(|rs| verify(&pubkey, &req, &rs));
            rec["request_hex"] = json!(hex(req.as_bytes()));
            rec["nonce_hex"] = json!(hex(&nonce));
            rec["sheet"] = json!(sheet);
            rec["request_sent_ms"] = json!(t_req.as_millis());
            rec["answer"] = json!(line);
            rec["answer_ms"] = json!(ms(ans.as_ref()));
            rec["deadline_passed"] = json!(timed_out && kill_after.is_none());
            rec["helper_eof"] = json!(helper_eof);
            rec["verify"] = json!(verified);
            rec["exit"] = json!(status);
            rec["public_key_sec1_hex"] = json!(hex(&pubkey));
            tries.push(rec);
            answer = json!({"answered_ready": fs, "answer": line, "verify": verified});
            break;
        }
        let v = json!({"ask": i, "tries": tries, "outcome": answer, "total_ms": t0.elapsed().as_millis()});
        eprintln!("{v}");
        if let Some(f) = &mut outf {
            let _ = writeln!(f, "{v}");
        }
        // A refused PIN ends the run: the next ask would VERIFY the same PIN
        // and spend another retry (round-1 pre-check, MAJOR 1).
        if matches!(
            answer["answer"].as_str(),
            Some("failed pin_wrong" | "failed pin_blocked")
        ) {
            eprintln!("piv-spike parent: stopping — the PIN was refused; no further ask");
            break;
        }
        // The abandoned ask: how soon a fresh process reaches the card again.
        if kill_after.is_some() && a.flag("probe-after-kill") {
            probe_until_ready(allowed[0], &mut outf, a.get("probe-log"));
        }
        if let Some(p) = a.get("pause-ms") {
            std::thread::sleep(Duration::from_millis(p.parse().unwrap_or(0)));
        }
    }
}

fn probe_until_ready(serial: u32, outf: &mut Option<std::fs::File>, log_path: Option<&str>) {
    let t = Instant::now();
    // Every reader's connect / SELECT / GET SERIAL outcome and its PC/SC
    // error, so "busy" is never flattened into "absent".
    let mut log = Log::open(log_path, log_path.is_none());
    let mut attempts = Vec::new();
    while t.elapsed() < Duration::from_secs(30) {
        let ta = Instant::now();
        let r = piv::establish(&mut log).and_then(|ctx| {
            let tok = piv::open_pinned(&ctx, serial, &mut log)?;
            let s = piv::get_serial(&tok.card, &mut log).ok().flatten();
            tok.disconnect(&mut log, Disposition::LeaveCard);
            Ok(s)
        });
        attempts.push(json!({"at_ms": t.elapsed().as_millis(), "ms": ta.elapsed().as_millis(), "result": format!("{r:?}")}));
        if matches!(r, Ok(Some(_))) {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let v = json!({"probe_after_kill": attempts});
    eprintln!("{v}");
    if let Some(f) = outf {
        let _ = writeln!(f, "{v}");
    }
}

/// G6: READ a slot and write a format-2-SHAPED file into a SCRATCH directory
/// (never a seat's state dir). No proving signature: the real enroll is 7.2a's
/// (Linux) and 7.2b's (Mac).
fn cmd_enroll_read(a: &Args) {
    let serial = serials(a, false)[0];
    let dir = a.req("out-dir");
    // The RESOLVED path: the nearest existing ancestor canonicalized (symlinks
    // and `..` followed), the rest appended; compared case-insensitively
    // (APFS). Round-1 pre-check, minor 2.
    let resolve = |d: &Path| {
        let mut p =
            std::path::absolute(d).unwrap_or_else(|e| die(&format!("{}: {e}", d.display())));
        let mut tail = Vec::new();
        while !p.exists() {
            tail.push(p.file_name().map(|n| n.to_owned()).unwrap_or_default());
            if !p.pop() {
                break;
            }
        }
        let mut c = p.canonicalize().unwrap_or(p);
        for t in tail.into_iter().rev() {
            c.push(t);
        }
        c
    };
    let abs = resolve(Path::new(dir));
    let lower = abs.to_string_lossy().to_lowercase();
    // proxenos-store's default_state_dir on each OS (XDG_DATA_HOME honoured),
    // resolved the same way: a symlinked HOME (/home -> /var/home on an
    // Atomic Fedora box) must not let the canonical `abs` slip past it.
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let state_dirs = [
        std::env::var_os("XDG_DATA_HOME").map(|d| Path::new(&d).join("proxenos")),
        home.as_ref().map(|h| h.join(".local/share/proxenos")),
        home.as_ref()
            .map(|h| h.join("Library/Application Support/proxenos")),
    ]
    .map(|s| s.map(|s| resolve(&s)));
    if lower.contains(".proxenos")
        || lower.contains("approval/factors")
        || state_dirs
            .iter()
            .flatten()
            .any(|s| lower.starts_with(&s.to_string_lossy().to_lowercase()))
    {
        die("enroll-read writes to a scratch dir only, never a seat's state dir");
    }
    let mut log = Log::open(a.get("log"), a.flag("echo"));
    let (_ctx, tok) = open(serial, &mut log);
    let c = &tok.card;
    let version = piv::get_version(c, &mut log)
        .ok()
        .flatten()
        .unwrap_or_else(|| die("no version"));
    let m = piv::get_metadata(c, piv::SLOT_9C, &mut log)
        .ok()
        .filter(piv::Resp::ok)
        .map(|r| piv::parse_key_metadata(&r.data))
        .unwrap_or_else(|| die("9c: no metadata (empty slot?)"));
    let leaf = piv::attest(c, piv::SLOT_9C, &mut log)
        .ok()
        .filter(piv::Resp::ok)
        .map(|r| r.data);
    let f9 = piv::get_f9_cert(c, &mut log)
        .ok()
        .filter(piv::Resp::ok)
        .and_then(|r| piv::cert_from_object(&r.data));
    let pubkey = m.public_key.clone().unwrap_or_default();
    let fp = FactorPublicKey::from_sec1(&pubkey)
        .map(|k| k.fingerprint())
        .unwrap_or_default();
    let body = json!({
        "format": 2, "factor_kind": "yubikey_piv", "policy": "pin_touch",
        "public_key_sec1_hex": hex(&pubkey),
        "created_at": a.get("created-at").unwrap_or("spike"),
        "yubikey_piv": {"serial": serial, "slot": "9c", "firmware": format!("{}.{}.{}", version[0], version[1], version[2]),
                        "attestation_der_hex": leaf.as_deref().map(hex), "attestation_issuer_der_hex": f9.as_deref().map(hex)},
    });
    let path = Path::new(dir).join(format!("yubikey_piv-{serial}-9c.json"));
    std::fs::create_dir_all(dir).ok();
    std::fs::write(
        &path,
        serde_json::to_string_pretty(&body).unwrap_or_default(),
    )
    .unwrap_or_else(|e| die(&format!("{e}")));
    let out = json!({"wrote": path, "fingerprint": fp, "public_key_sec1_hex": hex(&pubkey),
                     "metadata": {"pin_policy": m.pin_policy, "touch_policy": m.touch_policy, "origin": m.origin}});
    log.event("enroll_read", out.clone());
    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    tok.disconnect(&mut log, Disposition::LeaveCard);
}

/// `decode --der F [--f9 F]`: offline; the decoded serial must equal --serial.
fn cmd_decode(a: &Args) {
    let serial = serials(a, false)[0];
    let der = std::fs::read(a.req("der")).unwrap_or_else(|e| die(&format!("{e}")));
    let d = attest::decode(&der);
    let f9 = a
        .get("f9")
        .map(|p| attest::decode(&std::fs::read(p).unwrap_or_else(|e| die(&format!("{e}")))));
    let out = json!({
        "leaf": d.as_ref().map(attest::Decoded::to_json).unwrap_or_else(|e| json!({"error": e})),
        "serial_matches_pinned": d.as_ref().ok().map(|d| d.serial == Some(serial)),
        "f9": f9.as_ref().map(|f| f.as_ref().map(attest::Decoded::to_json).unwrap_or_else(|e| json!({"error": e}))),
        "f9_subject_is_leaf_issuer": match (&d, &f9) { (Ok(l), Some(Ok(f))) => json!(l.issuer_der == f.subject_der), _ => Value::Null },
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
}

/// `request --nonce-hex N`: the request bytes for the fixed inputs (the Mac
/// parent's job input). `verify --nonce-hex N --pubkey-hex P --sig-hex S`:
/// offline verify (+ the high-S twin), for CryptoTokenKit signatures.
fn cmd_request(a: &Args) {
    let _ = serials(a, false);
    let nonce: [u8; 32] = a
        .get("nonce-hex")
        .and_then(unhex)
        .and_then(|v| v.try_into().ok())
        .unwrap_or(G1_NONCE);
    let req = request(&nonce);
    println!(
        "{}",
        json!({"request": request_inputs(&nonce), "request_hex": hex(req.as_bytes())})
    );
}

fn cmd_verify(a: &Args) {
    let _ = serials(a, false);
    let nonce: [u8; 32] = a
        .get("nonce-hex")
        .and_then(unhex)
        .and_then(|v| v.try_into().ok())
        .unwrap_or(G1_NONCE);
    let req = request(&nonce);
    let pubkey = unhex(a.req("pubkey-hex")).unwrap_or_else(|| die("--pubkey-hex"));
    let sig = unhex(a.req("sig-hex")).unwrap_or_else(|| die("--sig-hex"));
    let (low, was_high) = match sig.len() {
        64 => {
            let s = Signature::from_slice(&sig).unwrap_or_else(|_| die("bad r||s"));
            match s.normalize_s() {
                Some(n) => (<[u8; 64]>::from(n.to_bytes()), true),
                None => (<[u8; 64]>::from(s.to_bytes()), false),
            }
        }
        _ => rs_from_der(&sig)
            .map(|p| (p.1, p.2))
            .unwrap_or_else(|| die("bad DER")),
    };
    println!(
        "{}",
        json!({"verify_as_given": verify(&pubkey, &req, &sig), "given_was_high_s": was_high,
               "verify_low_s": verify(&pubkey, &req, &low), "verify_high_s_twin": verify(&pubkey, &req, &high_s_twin(&low))})
    );
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = argv.first().cloned() else {
        die(
            "usage: piv-spike <info|g1|g2|g12|helper|parent|enroll-read|decode|request|verify> --serial <n> …",
        )
    };
    let a = Args::parse(&argv[1..]);
    match cmd.as_str() {
        "info" => cmd_info(&a),
        "g1" => cmd_g1(&a),
        "g2" => cmd_g2(&a),
        "g12" => cmd_g12(&a),
        "helper" => cmd_helper(&a),
        "parent" => cmd_parent(&a),
        "enroll-read" => cmd_enroll_read(&a),
        "decode" => cmd_decode(&a),
        "request" => cmd_request(&a),
        "verify" => cmd_verify(&a),
        _ => die(&format!("unknown subcommand {cmd}")),
    }
}

#[cfg(test)]
mod tests {
    use p256::ecdsa::SigningKey;
    use p256::ecdsa::signature::hazmat::PrehashSigner as _;

    use super::*;

    /// The token's path offline: a P-256 key signs SHA-256(request) as a
    /// PRE-HASHED digest (what GENERAL AUTHENTICATE gets), and the workspace's
    /// verify — which hashes inside — accepts the low-S r‖s.
    #[test]
    fn prehashed_digest_signature_verifies_with_the_workspace_verify() {
        let sk = SigningKey::from_bytes(&[7u8; 32].into()).unwrap();
        let pubkey = sk
            .verifying_key()
            .to_encoded_point(false)
            .as_bytes()
            .to_vec();
        let req = request(&G1_NONCE);
        let digest: [u8; 32] = Sha256::digest(req.as_bytes()).into();
        let sig: Signature = sk.sign_prehash(&digest).unwrap();
        let (_, low, _) = rs_from_der(sig.to_der().as_bytes()).unwrap();
        assert_eq!(verify(&pubkey, &req, &low), json!(true));
        // Another request's bytes never verify.
        assert_eq!(verify(&pubkey, &request(&[9u8; 32]), &low), json!(false));
        // The twin is a different, high-S encoding of the same signature.
        let twin = high_s_twin(&low);
        assert_ne!(twin, low);
        assert!(
            Signature::from_slice(&twin)
                .unwrap()
                .normalize_s()
                .is_some()
        );
    }

    #[test]
    fn metadata_and_ga_tlvs_parse() {
        // 01 11 | 02 03 02 | 03 01 | 04 43 { 86 41 04 … }
        let mut md = vec![
            0x01, 0x01, 0x11, 0x02, 0x02, 0x03, 0x02, 0x03, 0x01, 0x01, 0x04, 0x43, 0x86, 0x41,
            0x04,
        ];
        md.extend_from_slice(&[0xab; 64]);
        let m = piv::parse_key_metadata(&md);
        assert_eq!(
            (m.algorithm, m.pin_policy, m.touch_policy, m.origin),
            (Some(0x11), Some(3), Some(2), Some(1))
        );
        assert_eq!(m.public_key.as_ref().map(Vec::len), Some(65));
        assert_eq!(
            piv::ga_signature(&[0x7c, 0x04, 0x82, 0x02, 0x30, 0x00]),
            Some(vec![0x30, 0x00])
        );
        assert_eq!(
            piv::cert_from_object(&[0x53, 0x05, 0x70, 0x01, 0xaa, 0x71, 0x00]),
            Some(vec![0xaa])
        );
        assert_eq!(
            piv::parse_pin_retries(&[0x01, 0x01, 0x00, 0x06, 0x02, 0x03, 0x02]),
            Some((3, 2))
        );
        // A two-byte length.
        let mut long = vec![0x53, 0x82, 0x01, 0x00];
        long.extend_from_slice(&[0u8; 256]);
        assert_eq!(
            piv::tlv(&long).map(|(t, v, r)| (t, v.len(), r.len())),
            Some((0x53, 256, 0))
        );
    }
}
