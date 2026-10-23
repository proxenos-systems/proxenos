// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! P6-3's table: absent, symlinked, wrong mode, wrong owner, malformed, valid —
//! and the directory's own checks.

use std::os::unix::fs::PermissionsExt as _;

use super::*;

/// A valid uncompressed P-256 point (the CryptoKit vector's key,
/// `proxenos-grants/tests/vectors/approval-cryptokit-v1.json`).
pub(crate) const PUBLIC_KEY_HEX: &str = "0446e7778b3a6219ce0941fa5c4c9a3cf2742567440fac5e1b779ff04941cd668f8da21b67c49e0c5329d3e6538a37c84248aff1b0d8bebe767f6da39f57dca694";

pub(crate) fn valid_json() -> String {
    serde_json::json!({
        "format": 1,
        "factor_kind": "macos_secure_enclave",
        "policy": "biometry_current_set",
        "public_key_sec1_hex": PUBLIC_KEY_HEX,
        "blob_hex": "ab".repeat(569),
        "domain_state_hash_hex": "59".repeat(32),
        "created_at": "2026-09-30T01:02:03Z",
    })
    .to_string()
}

fn with(field: &str, value: serde_json::Value) -> String {
    let mut v: serde_json::Value = serde_json::from_str(&valid_json()).unwrap();
    v[field] = value;
    v.to_string()
}

fn uid() -> u32 {
    rustix::process::geteuid().as_raw()
}

struct Rig {
    _tmp: tempfile::TempDir,
    dir: PathBuf,
}

impl Rig {
    fn new() -> Self {
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = factors_dir(tmp.path());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        Self { _tmp: tmp, dir }
    }

    fn write(&self, name: &str, text: &str, mode: u32) -> PathBuf {
        let path = self.dir.join(name);
        std::fs::write(&path, text).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        path
    }
}

#[test]
fn an_absent_directory_is_no_factor_and_no_complaint() {
    let tmp = tempfile::TempDir::new().unwrap();
    let read = read_enrolled(&factors_dir(tmp.path()), uid());
    assert!(read.factors.is_empty());
    assert!(read.rejected.is_empty());
}

#[test]
fn a_valid_file_is_one_factor() {
    let rig = Rig::new();
    let path = rig.write("macos_secure_enclave.json", &valid_json(), 0o600);
    let read = read_enrolled(&rig.dir, uid());
    assert!(read.rejected.is_empty(), "{:?}", read.rejected);
    assert_eq!(read.factors.len(), 1);
    let e = &read.factors[0];
    assert_eq!(e.path, path);
    assert_eq!(e.factor.kind, FactorKind::MacosSecureEnclave);
    assert_eq!(e.factor.policy.as_str(), "biometry_current_set");
    assert_eq!(e.factor.registration.as_str(), "seat_enrolled");
    assert_eq!(
        crate::approval::encode_lower_hex(e.factor.public_key.sec1_bytes()),
        PUBLIC_KEY_HEX
    );
    // 0400 carries no group/other bit either.
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o400)).unwrap();
    assert_eq!(read_enrolled(&rig.dir, uid()).factors.len(), 1);
}

#[test]
fn a_symlinked_file_is_refused_even_to_a_valid_target() {
    let rig = Rig::new();
    let target = rig.write("real.txt", &valid_json(), 0o600);
    std::os::unix::fs::symlink(&target, rig.dir.join("macos_secure_enclave.json")).unwrap();
    let read = read_enrolled(&rig.dir, uid());
    assert!(read.factors.is_empty());
    assert_eq!(read.rejected.len(), 1);
    assert_eq!(read.rejected[0].1, Rejected::Symlink);
}

#[test]
fn any_group_or_other_bit_is_refused() {
    for mode in [0o640, 0o604, 0o620, 0o602, 0o644, 0o666, 0o610] {
        let rig = Rig::new();
        rig.write("macos_secure_enclave.json", &valid_json(), mode);
        let read = read_enrolled(&rig.dir, uid());
        assert!(read.factors.is_empty(), "{mode:o}");
        assert_eq!(read.rejected[0].1, Rejected::WrongMode, "{mode:o}");
    }
}

/// The owner check on the FILE (the directory's own check fires first in
/// `read_enrolled`, so the file's is exercised directly).
#[test]
fn a_file_another_uid_owns_is_refused() {
    let rig = Rig::new();
    let path = rig.write("macos_secure_enclave.json", &valid_json(), 0o600);
    assert!(read_one(&path, uid()).is_ok());
    assert_eq!(read_one(&path, uid() + 1), Err(Rejected::WrongOwner));
}

#[test]
fn the_directory_is_checked_before_any_file() {
    let rig = Rig::new();
    rig.write("macos_secure_enclave.json", &valid_json(), 0o600);
    assert_eq!(
        read_enrolled(&rig.dir, uid() + 1).rejected[0].1,
        Rejected::DirWrongOwner
    );
    for mode in [0o720, 0o702, 0o777] {
        std::fs::set_permissions(&rig.dir, std::fs::Permissions::from_mode(mode)).unwrap();
        let read = read_enrolled(&rig.dir, uid());
        assert!(read.factors.is_empty(), "{mode:o}");
        assert_eq!(
            read.rejected[0].1,
            Rejected::DirWritableByOthers,
            "{mode:o}"
        );
    }
    // Read-only for group/other is not a write path, so it stands.
    std::fs::set_permissions(&rig.dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(read_enrolled(&rig.dir, uid()).factors.len(), 1);

    let tmp = tempfile::TempDir::new().unwrap();
    let approval = tmp.path().join("approval");
    std::fs::create_dir_all(&approval).unwrap();
    std::os::unix::fs::symlink(&rig.dir, approval.join("factors")).unwrap();
    let read = read_enrolled(&factors_dir(tmp.path()), uid());
    assert!(read.factors.is_empty());
    assert_eq!(read.rejected[0].1, Rejected::DirNotADirectory);
}

#[test]
fn a_fifo_or_a_directory_entry_is_not_a_regular_file() {
    let rig = Rig::new();
    let fifo = rig.dir.join("fifo.json");
    let status = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .unwrap();
    assert!(status.success());
    std::fs::create_dir(rig.dir.join("dir.json")).unwrap();
    // Returns rather than blocking on the FIFO's open (O_NONBLOCK).
    let read = read_enrolled(&rig.dir, uid());
    assert!(read.factors.is_empty());
    let reasons: Vec<Rejected> = read.rejected.iter().map(|r| r.1).collect();
    assert_eq!(
        reasons,
        [Rejected::NotARegularFile, Rejected::NotARegularFile]
    );
}

#[test]
fn an_oversize_file_is_refused() {
    let rig = Rig::new();
    let big = format!("{}{}", valid_json(), " ".repeat(17 * 1024));
    rig.write("macos_secure_enclave.json", &big, 0o600);
    assert_eq!(
        read_enrolled(&rig.dir, uid()).rejected[0].1,
        Rejected::TooLarge
    );
}

#[test]
fn only_non_dot_json_names_are_read_in_name_order() {
    let rig = Rig::new();
    rig.write("b.json", &valid_json(), 0o600);
    rig.write("a.json", &valid_json(), 0o600);
    rig.write(".macos_secure_enclave.json.tmp", "garbage", 0o600);
    rig.write("notes.txt", "garbage", 0o644);
    let read = read_enrolled(&rig.dir, uid());
    assert!(read.rejected.is_empty(), "{:?}", read.rejected);
    let names: Vec<_> = read
        .factors
        .iter()
        .map(|e| e.path.file_name().unwrap().to_owned())
        .collect();
    assert_eq!(names, ["a.json", "b.json"]);
}

#[test]
fn malformed_contents_are_no_factor() {
    let rows: Vec<(&str, String, Rejected)> = vec![
        ("not json", "{".into(), Rejected::Malformed),
        (
            "unknown field",
            with("build_stamp", serde_json::json!("x")),
            Rejected::Malformed,
        ),
        (
            "missing field",
            {
                let mut v: serde_json::Value = serde_json::from_str(&valid_json()).unwrap();
                v.as_object_mut().unwrap().remove("domain_state_hash_hex");
                v.to_string()
            },
            Rejected::Malformed,
        ),
        // gortyn/7.1 (P7-2): the flipped pin. A format-1 body saying
        // `format: 2` is read by format 2's strict shape, where `blob_hex`
        // is an unknown field.
        (
            "format 2",
            with("format", serde_json::json!(2)),
            Rejected::Malformed,
        ),
        (
            "format 3",
            with("format", serde_json::json!(3)),
            Rejected::UnknownFormat,
        ),
        (
            "no format",
            {
                let mut v: serde_json::Value = serde_json::from_str(&valid_json()).unwrap();
                v.as_object_mut().unwrap().remove("format");
                v.to_string()
            },
            Rejected::Malformed,
        ),
        (
            "unknown kind",
            with("factor_kind", serde_json::json!("yubikey_fido2")),
            Rejected::UnknownKind,
        ),
        // gortyn/7.1: `yubikey_piv` is a KNOWN kind now, and format 1 is the
        // Touch ID kind's alone — with the kind's own policy too.
        (
            "format 1 naming yubikey_piv",
            with("factor_kind", serde_json::json!("yubikey_piv")),
            Rejected::KindDataMismatch,
        ),
        (
            "format 1 naming yubikey_piv with pin_touch",
            {
                let mut v: serde_json::Value = serde_json::from_str(&valid_json()).unwrap();
                v["factor_kind"] = serde_json::json!("yubikey_piv");
                v["policy"] = serde_json::json!("pin_touch");
                v.to_string()
            },
            Rejected::KindDataMismatch,
        ),
        (
            "weaker policy",
            with("policy", serde_json::json!("biometry_any")),
            Rejected::WrongPolicy,
        ),
        (
            "uppercase key hex",
            with(
                "public_key_sec1_hex",
                serde_json::json!(PUBLIC_KEY_HEX.to_ascii_uppercase()),
            ),
            Rejected::BadPublicKey,
        ),
        (
            "compressed key",
            with(
                "public_key_sec1_hex",
                serde_json::json!(format!("02{}", &PUBLIC_KEY_HEX[2..66])),
            ),
            Rejected::BadPublicKey,
        ),
        (
            "off-curve key",
            with(
                "public_key_sec1_hex",
                serde_json::json!(format!("{}95", &PUBLIC_KEY_HEX[..128])),
            ),
            Rejected::BadPublicKey,
        ),
        (
            "empty blob",
            with("blob_hex", serde_json::json!("")),
            Rejected::BadBlob,
        ),
        (
            "oversize blob",
            with("blob_hex", serde_json::json!("ab".repeat(4097))),
            Rejected::BadBlob,
        ),
        (
            "odd blob",
            with("blob_hex", serde_json::json!("abc")),
            Rejected::BadBlob,
        ),
        (
            "short hash",
            with("domain_state_hash_hex", serde_json::json!("59".repeat(31))),
            Rejected::BadDomainStateHash,
        ),
        (
            "bad created_at",
            with("created_at", serde_json::json!("yesterday")),
            Rejected::BadCreatedAt,
        ),
    ];
    for (what, text, want) in rows {
        assert_eq!(
            parse("macos_secure_enclave.json", &text),
            Err(want),
            "{what}"
        );
        let rig = Rig::new();
        rig.write("macos_secure_enclave.json", &text, 0o600);
        let read = read_enrolled(&rig.dir, uid());
        assert!(read.factors.is_empty(), "{what}");
        assert_eq!(read.rejected[0].1, want, "{what}");
    }
    assert!(parse("macos_secure_enclave.json", &valid_json()).is_ok());
}

/// Each refusal names itself distinctly in the startup log, in the log's
/// snake_case vocabulary.
#[test]
fn every_rejection_reason_has_its_own_log_string() {
    let all = [
        Rejected::DirNotADirectory,
        Rejected::DirWrongOwner,
        Rejected::DirWritableByOthers,
        Rejected::DirUnreadable,
        Rejected::Symlink,
        Rejected::NotARegularFile,
        Rejected::WrongOwner,
        Rejected::WrongMode,
        Rejected::TooLarge,
        Rejected::Unreadable,
        Rejected::Malformed,
        Rejected::UnknownFormat,
        Rejected::UnknownKind,
        Rejected::WrongPolicy,
        Rejected::BadPublicKey,
        Rejected::BadBlob,
        Rejected::BadDomainStateHash,
        Rejected::BadCreatedAt,
        Rejected::KindDataMismatch,
        Rejected::BadToken,
        Rejected::AttestationRefused,
    ];
    let strings: std::collections::BTreeSet<&str> = all.iter().map(|r| r.as_str()).collect();
    assert_eq!(strings.len(), all.len());
    for s in strings {
        assert!(
            s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
            "{s}"
        );
    }
}

// ---- gortyn/7.1 (P7-2): format 2, re-derived from the attestation ----

/// gortyn/7.0's G5 vectors: two real 9c attestation leaves and their f9
/// issuers, with the values the APDUs read (the attestation crate's own
/// vector file, so the decode's tests and these read the same bytes).
const G5: &str =
    include_str!("../../../proxenos-piv-attestation/tests/vectors/attestation-g5-v1.json");

/// One recorded token, as the format-2 file spells its fields.
pub(crate) struct Token {
    pub serial: u32,
    pub firmware: String,
    pub key_hex: String,
    pub leaf_hex: String,
    pub issuer_hex: String,
}

fn token(firmware: &str) -> Token {
    let doc: serde_json::Value = serde_json::from_str(G5).unwrap();
    let v = doc["vectors"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["firmware"] == firmware)
        .unwrap();
    let s = |k: &str| v[k].as_str().unwrap().to_owned();
    Token {
        serial: u32::try_from(v["serial"].as_u64().unwrap()).unwrap(),
        firmware: s("firmware"),
        key_hex: s("public_key_sec1_hex"),
        leaf_hex: s("leaf_der_hex"),
        issuer_hex: s("issuer_der_hex"),
    }
}

/// 39070350, fw 5.8.0.
pub(crate) fn token_580() -> Token {
    token("5.8.0")
}

/// 31781758, fw 5.7.1.
pub(crate) fn token_571() -> Token {
    token("5.7.1")
}

pub(crate) fn v2_name(serial: u32, slot: &str) -> String {
    format!("yubikey_piv-{serial}-{slot}.json")
}

/// The file `enroll` writes for `t`'s slot 9c.
pub(crate) fn v2_value(t: &Token) -> serde_json::Value {
    serde_json::json!({
        "format": 2,
        "factor_kind": "yubikey_piv",
        "policy": "pin_touch",
        "public_key_sec1_hex": t.key_hex,
        "created_at": "2026-10-13T21:47:01Z",
        "yubikey_piv": {
            "serial": t.serial,
            "slot": "9c",
            "firmware": t.firmware,
            "attestation_der_hex": t.leaf_hex,
            "attestation_issuer_der_hex": t.issuer_hex,
        },
    })
}

/// `hex` with its ONE byte-aligned occurrence of `from` replaced by `to`, the
/// same length: a leaf edited as a forger would. Nothing verifies the leaf's
/// signature (`docs/future/0242`), so the decode reads it as genuine.
pub(crate) fn splice_hex(hex: &str, from: &str, to: &str) -> String {
    assert_eq!(from.len(), to.len(), "a splice keeps the length");
    let hits: Vec<usize> = hex
        .match_indices(from)
        .map(|(i, _)| i)
        .filter(|i| i % 2 == 0)
        .collect();
    assert_eq!(hits.len(), 1, "splice target {from} must occur once");
    let mut out = hex.to_owned();
    out.replace_range(hits[0]..hits[0] + from.len(), to);
    out
}

/// The 5.8.0 leaf's firmware extension, OCTET STRING { 05 08 00 }.
pub(super) const LEAF_FIRMWARE_580: &str = "0403050800";
/// The policy extension's OID tail and value, OCTET STRING { 03 02 }.
pub(super) const LEAF_POLICY: &str = "0a030804020302";
/// The leaf subject's tail, "…Attestation 9c".
const LEAF_SUBJECT_9C: &str = "6f6e203963";
/// The 5.8.0 leaf's serial, INTEGER 39070350.
const LEAF_SERIAL_580: &str = "020402542a8e";

fn edited(t: &Token, edit: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut v = v2_value(t);
    edit(&mut v);
    v.to_string()
}

/// `parse` and the directory read agree on every row: the file is written
/// under `name` and read back.
fn assert_rejected(what: &str, name: &str, text: &str, want: Rejected) {
    assert_eq!(parse(name, text), Err(want), "{what}");
    let rig = Rig::new();
    rig.write(name, text, 0o600);
    let read = read_enrolled(&rig.dir, uid());
    assert!(read.factors.is_empty(), "{what}");
    assert_eq!(read.rejected[0].1, want, "{what}");
}

#[test]
fn a_valid_format_2_file_is_one_yubikey_factor() {
    for t in [token_580(), token_571()] {
        let rig = Rig::new();
        let name = v2_name(t.serial, "9c");
        let path = rig.write(&name, &v2_value(&t).to_string(), 0o600);
        let read = read_enrolled(&rig.dir, uid());
        assert!(read.rejected.is_empty(), "{name}: {:?}", read.rejected);
        let [e] = &read.factors[..] else {
            panic!("{name}: one factor")
        };
        assert_eq!(e.path, path);
        assert_eq!(e.factor.kind, FactorKind::YubikeyPiv);
        assert_eq!(e.factor.policy.as_str(), "pin_touch");
        assert_eq!(e.factor.registration.as_str(), "seat_enrolled");
        let key = FactorPublicKey::from_sec1(&decode_lower_hex(&t.key_hex).unwrap()).unwrap();
        assert_eq!(e.factor.public_key.fingerprint(), key.fingerprint());
    }
}

/// gortyn/7.2b (P7-14, M7.2b E1): the file the Mac helper's `enroll --kind
/// yubikey_piv` WROTE for the keyring key, byte for byte — the Swift writer
/// and this reader agree on format 2, and on the factor's fingerprint.
const M72B_E1: &str = include_str!("../../tests/vectors/enrollment-m72b-e1.json");

#[test]
fn the_mac_helpers_enrolled_file_reads_as_one_yubikey_factor() {
    let doc: serde_json::Value = serde_json::from_str(M72B_E1).unwrap();
    let (name, text) = (
        doc["file_name"].as_str().unwrap(),
        doc["file_text"].as_str().unwrap(),
    );
    let t = token_571();
    assert_eq!(name, v2_name(t.serial, "9c"));
    let rig = Rig::new();
    rig.write(name, text, 0o600);
    let read = read_enrolled(&rig.dir, uid());
    assert!(read.rejected.is_empty(), "{:?}", read.rejected);
    let [e] = &read.factors[..] else {
        panic!("one factor")
    };
    assert_eq!(e.factor.kind, FactorKind::YubikeyPiv);
    assert_eq!(e.factor.policy.as_str(), "pin_touch");
    let key = FactorPublicKey::from_sec1(&decode_lower_hex(&t.key_hex).unwrap()).unwrap();
    assert_eq!(e.factor.public_key.fingerprint(), key.fingerprint());
    assert_eq!(
        e.factor.public_key.fingerprint(),
        doc["enroll_fingerprint"].as_str().unwrap(),
        "the helper's `ok` line and proxd name the factor alike"
    );
}

/// The Touch ID file sorts before every token file (`m` < `y`), and tokens by
/// serial: the order a later selection reads them in.
#[test]
fn a_seat_reads_touch_id_and_two_tokens_in_name_order() {
    let rig = Rig::new();
    rig.write("macos_secure_enclave.json", &valid_json(), 0o600);
    for t in [token_580(), token_571()] {
        rig.write(&v2_name(t.serial, "9c"), &v2_value(&t).to_string(), 0o600);
    }
    let read = read_enrolled(&rig.dir, uid());
    assert!(read.rejected.is_empty(), "{:?}", read.rejected);
    let names: Vec<_> = read
        .factors
        .iter()
        .map(|e| e.path.file_name().unwrap().to_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        names,
        [
            "macos_secure_enclave.json",
            "yubikey_piv-31781758-9c.json",
            "yubikey_piv-39070350-9c.json"
        ]
    );
    let kinds: Vec<_> = read.factors.iter().map(|e| e.factor.kind).collect();
    assert_eq!(
        kinds,
        [
            FactorKind::MacosSecureEnclave,
            FactorKind::YubikeyPiv,
            FactorKind::YubikeyPiv
        ]
    );
}

/// P7-2's table, in the read's precedence order: the shape, the kind and its
/// object, the policy, the key, the timestamp, the hex, the decode, the JSON
/// and the name against the leaf.
#[test]
fn format_2_refuses_every_malformed_or_disagreeing_field() {
    let (t, other) = (token_580(), token_571());
    let name = v2_name(t.serial, "9c");
    let piv = |field: &'static str, value: serde_json::Value| {
        edited(&t, move |v| v["yubikey_piv"][field] = value)
    };
    let top = |field: &'static str, value: serde_json::Value| edited(&t, move |v| v[field] = value);
    let mut rows: Vec<(String, String, String, Rejected)> = vec![
        (
            "not json".into(),
            name.clone(),
            "{".into(),
            Rejected::Malformed,
        ),
        (
            "an unknown top-level field".into(),
            name.clone(),
            top("build_stamp", serde_json::json!("x")),
            Rejected::Malformed,
        ),
        (
            "a format-1 blob in a format-2 file".into(),
            name.clone(),
            top("blob_hex", serde_json::json!("ab")),
            Rejected::Malformed,
        ),
        (
            "an unknown field in the object".into(),
            name.clone(),
            piv("touch_policy", serde_json::json!("always")),
            Rejected::Malformed,
        ),
        (
            "a serial spelled as a string".into(),
            name.clone(),
            piv("serial", serde_json::json!("39070350")),
            Rejected::Malformed,
        ),
        (
            "a negative serial".into(),
            name.clone(),
            piv("serial", serde_json::json!(-1)),
            Rejected::Malformed,
        ),
        (
            "a serial past 32 bits".into(),
            name.clone(),
            piv("serial", serde_json::json!(4_294_967_296u64)),
            Rejected::Malformed,
        ),
        (
            "format 3 with a format-2 body".into(),
            name.clone(),
            top("format", serde_json::json!(3)),
            Rejected::UnknownFormat,
        ),
        (
            "an unknown kind".into(),
            name.clone(),
            top("factor_kind", serde_json::json!("yubikey_fido2")),
            Rejected::UnknownKind,
        ),
        (
            "the Touch ID kind in format 2".into(),
            name.clone(),
            top("factor_kind", serde_json::json!("macos_secure_enclave")),
            Rejected::KindDataMismatch,
        ),
        (
            "no kind-named object".into(),
            name.clone(),
            edited(&t, |v| {
                v.as_object_mut().unwrap().remove("yubikey_piv");
            }),
            Rejected::KindDataMismatch,
        ),
        (
            "a null kind-named object".into(),
            name.clone(),
            top("yubikey_piv", serde_json::Value::Null),
            Rejected::KindDataMismatch,
        ),
        (
            "the Touch ID policy".into(),
            name.clone(),
            top("policy", serde_json::json!("biometry_current_set")),
            Rejected::WrongPolicy,
        ),
        (
            "a weaker token policy".into(),
            name.clone(),
            top("policy", serde_json::json!("pin_touch_cached")),
            Rejected::WrongPolicy,
        ),
        (
            "uppercase key hex".into(),
            name.clone(),
            top(
                "public_key_sec1_hex",
                serde_json::json!(t.key_hex.to_ascii_uppercase()),
            ),
            Rejected::BadPublicKey,
        ),
        (
            "a compressed key".into(),
            name.clone(),
            top(
                "public_key_sec1_hex",
                serde_json::json!(format!("02{}", &t.key_hex[2..66])),
            ),
            Rejected::BadPublicKey,
        ),
        (
            "a bad created_at".into(),
            name.clone(),
            top("created_at", serde_json::json!("yesterday")),
            Rejected::BadCreatedAt,
        ),
        (
            "an odd-length leaf".into(),
            name.clone(),
            piv(
                "attestation_der_hex",
                serde_json::json!(format!("{}0", t.leaf_hex)),
            ),
            Rejected::Malformed,
        ),
        (
            "uppercase leaf hex".into(),
            name.clone(),
            piv(
                "attestation_der_hex",
                serde_json::json!(t.leaf_hex.to_ascii_uppercase()),
            ),
            Rejected::Malformed,
        ),
        (
            "an empty leaf".into(),
            name.clone(),
            piv("attestation_der_hex", serde_json::json!("")),
            Rejected::Malformed,
        ),
        (
            "an empty issuer".into(),
            name.clone(),
            piv("attestation_issuer_der_hex", serde_json::json!("")),
            Rejected::Malformed,
        ),
        (
            "uppercase issuer hex".into(),
            name.clone(),
            piv(
                "attestation_issuer_der_hex",
                serde_json::json!(t.issuer_hex.to_ascii_uppercase()),
            ),
            Rejected::Malformed,
        ),
        (
            "a leaf that is no certificate".into(),
            name.clone(),
            piv("attestation_der_hex", serde_json::json!("3000")),
            Rejected::Malformed,
        ),
        (
            "the issuer given as the leaf".into(),
            name.clone(),
            piv("attestation_der_hex", serde_json::json!(t.issuer_hex)),
            Rejected::Malformed,
        ),
        // The PRD's arm: a genuine attestation for key A beside key B.
        (
            "the file's key is not the attested key".into(),
            name.clone(),
            top("public_key_sec1_hex", serde_json::json!(other.key_hex)),
            Rejected::KindDataMismatch,
        ),
        (
            "another firmware claimed".into(),
            name.clone(),
            piv("firmware", serde_json::json!("5.7.1")),
            Rejected::KindDataMismatch,
        ),
        (
            "the firmware spelled short".into(),
            name.clone(),
            piv("firmware", serde_json::json!("5.8")),
            Rejected::KindDataMismatch,
        ),
        (
            "the firmware zero-padded".into(),
            name.clone(),
            piv("firmware", serde_json::json!("05.8.0")),
            Rejected::KindDataMismatch,
        ),
        (
            "another serial claimed".into(),
            name.clone(),
            piv("serial", serde_json::json!(t.serial + 1)),
            Rejected::BadToken,
        ),
        (
            "another slot claimed".into(),
            name.clone(),
            piv("slot", serde_json::json!("9a")),
            Rejected::BadToken,
        ),
        (
            "the slot in uppercase".into(),
            name.clone(),
            piv("slot", serde_json::json!("9C")),
            Rejected::BadToken,
        ),
    ];
    for (what, bad_name) in [
        ("a name with another serial", v2_name(t.serial + 1, "9c")),
        ("a name with another slot", v2_name(t.serial, "9a")),
        ("a name for the other token", v2_name(other.serial, "9c")),
        ("a name without the token", "yubikey_piv.json".to_owned()),
        (
            "the Touch ID file's name",
            "macos_secure_enclave.json".to_owned(),
        ),
    ] {
        rows.push((
            what.into(),
            bad_name,
            v2_value(&t).to_string(),
            Rejected::BadToken,
        ));
    }
    // A forged LEAF beside an honest file: each spliced value disagrees with
    // the JSON that still states the token's real one.
    for (what, from, to, want) in [
        (
            "a forged serial in the leaf",
            LEAF_SERIAL_580,
            "020402542a8f",
            Rejected::BadToken,
        ),
        (
            "a forged firmware in the leaf",
            LEAF_FIRMWARE_580,
            "0403050900",
            Rejected::KindDataMismatch,
        ),
        (
            "a forged key in the leaf",
            &t.key_hex[..],
            &other.key_hex[..],
            Rejected::KindDataMismatch,
        ),
    ] {
        rows.push((
            what.into(),
            name.clone(),
            piv(
                "attestation_der_hex",
                serde_json::json!(splice_hex(&t.leaf_hex, from, to)),
            ),
            want,
        ));
    }
    for (what, name, text, want) in rows {
        assert_rejected(&what, &name, &text, want);
    }
}

/// D1 (ruled 2026-10-13): the read re-applies `enroll`'s refusals. Each file
/// here AGREES with its attestation — the JSON and the name state exactly what
/// the leaf says — so only the attestation itself can refuse it: one arm per
/// predicate arm, plus the decode's policy refusal, each `attestation_refused`.
#[test]
fn the_read_refuses_an_agreeing_file_whose_attestation_is_refused() {
    let t = token_580();
    let leaf_with = |from: &str, to: &str| splice_hex(&t.leaf_hex, from, to);
    let rows = [
        (
            "firmware 5.2.0, below 5.3",
            v2_name(t.serial, "9c"),
            edited(&t, |v| {
                v["yubikey_piv"]["attestation_der_hex"] =
                    serde_json::json!(leaf_with(LEAF_FIRMWARE_580, "0403050200"));
                v["yubikey_piv"]["firmware"] = serde_json::json!("5.2.0");
            }),
        ),
        (
            // The name check passes (it names 9a too); only the slot arm
            // refuses.
            "slot 9a, in a 9a file with 9a JSON",
            v2_name(t.serial, "9a"),
            edited(&t, |v| {
                v["yubikey_piv"]["attestation_der_hex"] =
                    serde_json::json!(leaf_with(LEAF_SUBJECT_9C, "6f6e203961"));
                v["yubikey_piv"]["slot"] = serde_json::json!("9a");
            }),
        ),
        (
            "touch CACHED",
            v2_name(t.serial, "9c"),
            edited(&t, |v| {
                v["yubikey_piv"]["attestation_der_hex"] =
                    serde_json::json!(leaf_with(LEAF_POLICY, "0a030804020303"));
            }),
        ),
    ];
    for (what, name, text) in rows {
        assert_rejected(what, &name, &text, Rejected::AttestationRefused);
    }
    // The boundary: 5.3.0 is admitted.
    let at_5_3 = edited(&t, |v| {
        v["yubikey_piv"]["attestation_der_hex"] =
            serde_json::json!(leaf_with(LEAF_FIRMWARE_580, "0403050300"));
        v["yubikey_piv"]["firmware"] = serde_json::json!("5.3.0");
    });
    assert!(parse(&v2_name(t.serial, "9c"), &at_5_3).is_ok());
}

/// owed/gortyn/phase-7/01: proxd makes the factors directory at startup. A
/// fresh state directory gets `approval/` and `approval/factors/`, with no
/// group or other bits, and proxd's own read accepts the directory (nothing
/// rejected); a second call changes nothing; an existing `approval/` keeps its
/// mode; a path that cannot be made (here `approval` is a file, so `factors`
/// cannot be) is a WARN naming it; and an absent state directory is never
/// made here (that is `Store::open`'s), only warned of. (A narrowing mode
/// splice, 0600, shows under any umask; a widening one, 0777, only under a
/// umask that lets group or other bits through, 022 included.)
#[test]
fn startup_makes_the_factors_directory_owner_only_and_warns_when_it_cannot() {
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let warned = |state: &Path| {
        let log = tempfile::NamedTempFile::new().unwrap();
        {
            let _guard = tracing::subscriber::set_default(
                tracing_subscriber::fmt()
                    .without_time()
                    .with_ansi(false)
                    .with_writer(log.reopen().unwrap())
                    .finish(),
            );
            ensure_factors_dir(state);
        }
        std::fs::read_to_string(log.path()).unwrap()
    };

    let state = tempfile::tempdir().unwrap();
    assert_eq!(warned(state.path()), "");
    let factors = factors_dir(state.path());
    // Owner rwx, no group or other bits: the owner bits hold under any
    // umask that leaves the owner alone; the rest is what 0700 asks for.
    for dir in [&state.path().join("approval"), &factors] {
        assert_eq!(mode(dir) & 0o700, 0o700, "{dir:?}");
        assert_eq!(mode(dir) & 0o077, 0, "{dir:?}");
    }
    let read = read_enrolled(&factors, uid());
    assert!(read.factors.is_empty() && read.rejected.is_empty());
    ensure_factors_dir(state.path());
    assert_eq!(std::fs::read_dir(&factors).unwrap().count(), 0);

    let state = tempfile::tempdir().unwrap();
    let approval = state.path().join("approval");
    std::fs::create_dir(&approval).unwrap();
    std::fs::set_permissions(&approval, std::fs::Permissions::from_mode(0o755)).unwrap();
    ensure_factors_dir(state.path());
    assert_eq!(
        mode(&approval),
        0o755,
        "an existing approval/ keeps its mode"
    );
    let factors = factors_dir(state.path());
    assert_eq!(mode(&factors) & 0o700, 0o700);
    assert_eq!(mode(&factors) & 0o077, 0);

    for (state, blocked) in [
        // `approval` a file: `factors` cannot be made under it.
        (tempfile::tempdir().unwrap(), true),
        // No state directory at all: `approval` cannot be made.
        (tempfile::tempdir().unwrap(), false),
    ] {
        let state_dir = if blocked {
            std::fs::write(state.path().join("approval"), "").unwrap();
            state.path().to_path_buf()
        } else {
            state.path().join("absent")
        };
        let failed = if blocked {
            factors_dir(&state_dir)
        } else {
            state_dir.join("approval")
        };
        let text = warned(&state_dir);
        assert!(
            text.contains(" WARN ")
                && text.contains("could not create the factors directory")
                && text.contains(&format!("path={}", failed.display())),
            "{text:?}"
        );
        if !blocked {
            assert!(
                !state_dir.exists(),
                "the state directory is never made here"
            );
        }
    }
}
