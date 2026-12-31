// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `compose-request --new` at the binary (future/0056 item 1; release-readiness
//! grant-plane Part A): the key source is stated per seat, and a run that
//! refuses for ANY reason leaves no minted key behind. The decision tables live
//! in `compose_keys`; this pins the composer's ordering, which they cannot see.
//! `an_existing_member_that_was_revoked_refuses_and_writes_no_request` is
//! `--existing`'s: a revoked member refuses at the binary too.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A scratch dir under the OS temp dir, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "compose-mint-{}-{tag}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn mesh_root(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mesh-root"))
        .args(args)
        .output()
        .unwrap()
}

/// An installed snapshot to compose against: `provision`'s epoch-1 artifact.
fn installed(scratch: &Scratch) -> PathBuf {
    let out = scratch.0.join("provisioned");
    let run = mesh_root(&[
        "provision",
        "--out",
        out.to_str().unwrap(),
        "--device",
        "00000000-0000-4000-8000-0000000000a1",
    ]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    out.join("snapshot-1.bin")
}

fn listing(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut v: Vec<String> = entries
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// The minted seat's keys land only after every other fallible step: a
/// grants manifest that cannot be read is found AFTER the `--new` loop, and
/// the run must leave the artifacts dir as it found it (it did not, before:
/// the loop minted first).
#[test]
fn a_mint_refused_by_a_later_check_leaves_no_key_behind() {
    let scratch = Scratch::new("later");
    let snapshot = installed(&scratch);
    let artifacts = scratch.0.join("artifacts");
    let run = mesh_root(&[
        "compose-request",
        "--installed",
        snapshot.to_str().unwrap(),
        "--out",
        scratch.0.join("request.json").to_str().unwrap(),
        "--lan-only",
        "--new",
        "lab",
        "--mint",
        "lab",
        "--artifacts",
        artifacts.to_str().unwrap(),
        "--grants",
        scratch.0.join("no-such-manifest.json").to_str().unwrap(),
        "--no-installed-grants",
    ]);
    assert!(!run.status.success(), "the unreadable manifest must refuse");
    assert_eq!(
        listing(&artifacts),
        Vec::<String>::new(),
        "no key was minted"
    );
    assert!(!scratch.0.join("request.json").exists());
}

/// A `--new` without a stated source refuses before anything is read or
/// written; with `--mint` the same run composes and mints.
#[test]
fn a_new_seat_without_a_stated_key_source_refuses() {
    let scratch = Scratch::new("unstated");
    let snapshot = installed(&scratch);
    let artifacts = scratch.0.join("artifacts");
    let out = scratch.0.join("request.json");
    let compose = |extra: &[&str]| {
        let mut args = vec![
            "compose-request",
            "--installed",
            snapshot.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--lan-only",
            "--grants-none",
            "--new",
            "lab",
            "--artifacts",
            artifacts.to_str().unwrap(),
        ];
        args.extend_from_slice(extra);
        mesh_root(&args)
    };
    let refused = compose(&[]);
    assert!(!refused.status.success());
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("states no key source"),
        "{}",
        String::from_utf8_lossy(&refused.stderr)
    );
    assert_eq!(listing(&artifacts), Vec::<String>::new());

    let minted = compose(&["--mint", "lab"]);
    assert!(
        minted.status.success(),
        "{}",
        String::from_utf8_lossy(&minted.stderr)
    );
    assert_eq!(
        listing(&artifacts),
        vec![
            "lab.capability.key",
            "lab.capability.pub",
            "lab.endpoint-id",
            "lab.secret"
        ]
    );
    assert!(out.exists());
}

/// `--out` is claimed BEFORE any key is written: an `--out` that cannot be
/// created (here, its directory does not exist) refuses with `--artifacts`
/// still empty, never leaving keys no request names.
#[test]
fn an_out_that_cannot_be_created_refuses_before_any_key_is_minted() {
    let scratch = Scratch::new("out");
    let snapshot = installed(&scratch);
    let artifacts = scratch.0.join("artifacts");
    let run = mesh_root(&[
        "compose-request",
        "--installed",
        snapshot.to_str().unwrap(),
        "--out",
        scratch.0.join("no-such-dir/request.json").to_str().unwrap(),
        "--lan-only",
        "--grants-none",
        "--new",
        "lab",
        "--mint",
        "lab",
        "--artifacts",
        artifacts.to_str().unwrap(),
    ]);
    assert!(!run.status.success(), "an uncreatable --out must refuse");
    assert_eq!(
        listing(&artifacts),
        Vec::<String>::new(),
        "no key was minted"
    );
}

/// `--mint`/`--adopt` state a `--new` seat's key source; with no `--new` (here
/// under `--transition`) they would be silently ignored, so the run refuses
/// with usage before anything is read or written (batch-2 verifier, B5).
#[test]
fn a_key_source_flag_without_a_new_seat_refuses_with_usage() {
    let scratch = Scratch::new("no-new");
    let snapshot = installed(&scratch);
    let run = mesh_root(&[
        "compose-request",
        "--installed",
        snapshot.to_str().unwrap(),
        "--out",
        scratch.0.join("request.json").to_str().unwrap(),
        "--lan-only",
        "--grants-none",
        "--transition",
        "--adopt",
        "odin",
    ]);
    assert_eq!(run.status.code(), Some(2), "usage, not a composed request");
    assert!(!scratch.0.join("request.json").exists());
}

/// `--adopt` from copied secrets alone back-fills the seat's public
/// convenience files (`<p>.endpoint-id`, `<p>.capability.pub`), as the old
/// read-or-generate path did; tools such as `coord-publish --agora-id <file>`
/// read them. The secrets are minted in one dir, and only the two secrets are
/// copied into a second, the "moving a seat back" shape.
#[test]
fn adopting_copied_secrets_back_fills_the_public_files() {
    let scratch = Scratch::new("backfill");
    let snapshot = installed(&scratch);
    let minted = scratch.0.join("minted");
    let adopted = scratch.0.join("adopted");
    let compose = |artifacts: &Path, flag: &str, out: &str| {
        mesh_root(&[
            "compose-request",
            "--installed",
            snapshot.to_str().unwrap(),
            "--out",
            scratch.0.join(out).to_str().unwrap(),
            "--lan-only",
            "--grants-none",
            "--new",
            "lab",
            flag,
            "lab",
            "--artifacts",
            artifacts.to_str().unwrap(),
        ])
    };
    assert!(compose(&minted, "--mint", "minted.json").status.success());
    std::fs::create_dir_all(&adopted).unwrap();
    for file in ["lab.secret", "lab.capability.key"] {
        std::fs::copy(minted.join(file), adopted.join(file)).unwrap();
    }

    let run = compose(&adopted, "--adopt", "adopted.json");
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    for file in ["lab.endpoint-id", "lab.capability.pub"] {
        assert_eq!(
            std::fs::read_to_string(adopted.join(file)).unwrap(),
            std::fs::read_to_string(minted.join(file)).unwrap(),
            "{file} back-filled from the adopted secrets"
        );
    }
}

/// `--existing` names a member that the installed snapshot lists as revoked,
/// whose cert that snapshot still carries (`provision --revoke`'s epoch 2):
/// the run refuses and writes no request. Its neighbour composes. This pins
/// that the composer hands the snapshot's revocation list to the check
/// (release-readiness owed t9/35).
#[test]
fn an_existing_member_that_was_revoked_refuses_and_writes_no_request() {
    let scratch = Scratch::new("revoked");
    let kept = "00000000-0000-4000-8000-0000000000a1";
    let revoked = "00000000-0000-4000-8000-0000000000b2";
    let provisioned = scratch.0.join("provisioned");
    let run = mesh_root(&[
        "provision",
        "--out",
        provisioned.to_str().unwrap(),
        "--device",
        kept,
        "--device",
        revoked,
        "--revoke",
        revoked,
    ]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let compose = |snapshot: &str, uuid: &str, out: &Path| {
        mesh_root(&[
            "compose-request",
            "--installed",
            provisioned.join(snapshot).to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--lan-only",
            "--grants-none",
            "--existing",
            uuid,
        ])
    };

    let out = scratch.0.join("revoked.json");
    let refused = compose("snapshot-2.bin", revoked, &out);
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(!refused.status.success(), "a revoked member must refuse");
    assert!(
        stderr.contains(revoked) && stderr.contains("REVOKED"),
        "{stderr}"
    );
    assert!(!out.exists());

    // The neighbour, and the same uuid before its revocation: both compose.
    for (snapshot, uuid) in [("snapshot-2.bin", kept), ("snapshot-1.bin", revoked)] {
        let out = scratch.0.join(format!("{snapshot}.json"));
        let run = compose(snapshot, uuid, &out);
        assert!(
            run.status.success(),
            "{snapshot}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(out.exists());
    }
}
