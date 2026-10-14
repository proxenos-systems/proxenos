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
        (
            "format 2",
            with("format", serde_json::json!(2)),
            Rejected::UnknownFormat,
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
        assert_eq!(parse(&text), Err(want), "{what}");
        let rig = Rig::new();
        rig.write("macos_secure_enclave.json", &text, 0o600);
        let read = read_enrolled(&rig.dir, uid());
        assert!(read.factors.is_empty(), "{what}");
        assert_eq!(read.rejected[0].1, want, "{what}");
    }
    assert!(parse(&valid_json()).is_ok());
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
