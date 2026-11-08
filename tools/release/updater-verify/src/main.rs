// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// updater-verify ("verifier B"): the operator's pre-publish check of a draft Release's updater
// signatures (docs/build/release.md). It mirrors tauri-plugin-updater 2.14.1, the version
// Cargo.lock pins, src/updater.rs verify_signature (:1901-1916) and verify_signed_version /
// signed_version (:1923-1967) line for line. A bump of tauri-plugin-updater re-reads those
// functions and updates this file before the next release is published:
// base64-decode the pubkey and the .sig, minisign-decode both, verify with allow_legacy = true,
// THEN check the trusted comment's `version:` against the announced version.
// Usage: updater-verify [--require-signed-version] <pubkey-base64> <file> <file.sig> <announced-version>
// Without the switch: the plugin default require_signed_version = false (config.rs:134). With it:
// what tauri.conf.json's `requireSignedVersion: true` makes the app do.
use std::str::FromStr;

use base64::Engine;
use minisign_verify::{PublicKey, Signature};
use semver::Version;

fn b64_to_string(s: &str) -> String {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(s.trim())
        .expect("not valid base64");
    String::from_utf8(bytes).expect("decoded base64 is not UTF-8")
}

fn signed_version(trusted_comment: &str) -> Option<&str> {
    trusted_comment
        .split('\t')
        .find_map(|field| field.strip_prefix("version:"))
}

fn main() {
    let mut args: Vec<String> = std::env::args().collect();
    let require_signed_version = args.get(1).map(String::as_str) == Some("--require-signed-version");
    if require_signed_version {
        args.remove(1);
    }
    if args.len() != 5 {
        eprintln!("usage: updater-verify [--require-signed-version] <pubkey-b64> <file> <file.sig> <announced-version>");
        std::process::exit(2);
    }
    let (file, announced_version) = (&args[2], args[4].as_str());
    let public_key = PublicKey::decode(&b64_to_string(&args[1])).expect("pubkey decode");
    let sig_b64 = std::fs::read_to_string(&args[3]).expect("read .sig");
    let signature = Signature::decode(&b64_to_string(&sig_b64)).expect("signature decode");
    let data = std::fs::read(file).expect("read file");

    if let Err(e) = public_key.verify(&data, &signature, true) {
        eprintln!("FAIL {file}: signature: {e}");
        std::process::exit(1);
    }
    println!("OK   {file}: signature verifies against the pinned updater pubkey");

    // Only after verify: the global signature covers the trusted comment.
    let trusted_comment = signature.trusted_comment();
    println!("     trusted comment: {trusted_comment:?}");

    let Some(signed) = signed_version(trusted_comment) else {
        if require_signed_version {
            eprintln!("FAIL {file}: no version: field (MissingSignedVersion)");
            std::process::exit(1);
        }
        println!("OK   {file}: no version: field; accepted because require_signed_version = false");
        return;
    };

    let matches = match (
        Version::from_str(signed.trim_start_matches('v')),
        Version::from_str(announced_version.trim_start_matches('v')),
    ) {
        (Ok(s), Ok(a)) => s == a,
        _ => signed == announced_version,
    };
    if matches {
        println!("OK   {file}: signed version {signed} == announced {announced_version}");
    } else {
        eprintln!("FAIL {file}: SignedVersionMismatch signed={signed} announced={announced_version}");
        std::process::exit(1);
    }
}
