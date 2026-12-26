// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The kept grant set's own file: what the keeper lets through to it, what
//! its writer says, and what a start makes of the file alone. What a start
//! makes of it beside the operator's file is the poller's (`install.rs`
//! tests).

use super::*;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use proxenos_mesh_cert::{GRANT_SET_PROFILE_V1, GrantSetPayload, MeshRoot};

/// Generous outer bound for every await.
const PATIENCE: Duration = Duration::from_secs(15);

const SEAT: &str = "00000000-0000-4000-8000-000000005ea7";

fn set(root: &MeshRoot, seq: u64) -> Vec<u8> {
    root.sign_grant_set(
        GRANT_SET_PROFILE_V1,
        seq,
        1_800_000_000,
        Some(SEAT),
        None,
        vec![],
    )
    .expect("sign set")
    .encode_to_vec()
}

/// Of two installs close together the file ends with the higher, in either
/// order of arrival, and a number already taken is not taken again with
/// other content. The start's own reader accepts what the writer made (on
/// Windows it judges the file and its folder).
#[tokio::test]
async fn of_installs_close_together_the_file_ends_with_the_highest() {
    let dir = tempfile::tempdir().unwrap();
    crate::custody_dir(dir.path());
    let mesh = dir.path().join("mesh");
    let (keeper, writer) = keep_grant_set(&mesh);
    keeper.keep(2, b"two");
    keeper.keep(3, b"three");
    keeper.keep(2, b"two again");
    keeper.keep(3, b"three, other content");
    // The keeper is gone before the writer first runs.
    drop(keeper);
    tokio::time::timeout(PATIENCE, writer)
        .await
        .expect("the writer ends when the last keeper is gone");
    let path = mesh.join(KEPT_SET_FILE);
    let read = proxenos_ipc::read_trusted_file_and_dir_at_boot(&path).await;
    assert_eq!(read.unwrap(), b"three");
    assert!(!mesh.join(KEPT_SET_TEMP).exists());
}

/// A lower number that comes after the higher one was written does not
/// reach the file either.
#[tokio::test]
async fn a_lower_number_after_a_written_one_is_not_written() {
    let dir = tempfile::tempdir().unwrap();
    crate::custody_dir(dir.path());
    let mesh = dir.path().join("mesh");
    let path = mesh.join(KEPT_SET_FILE);
    let (keeper, writer) = keep_grant_set(&mesh);
    let writer = tokio::spawn(writer);
    keeper.keep(2, b"two");
    tokio::time::timeout(PATIENCE, async {
        while std::fs::read(&path).ok().as_deref() != Some(b"two") {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("INSTRUMENT: the first set is written");
    keeper.keep(1, b"one");
    drop(keeper);
    tokio::time::timeout(PATIENCE, writer)
        .await
        .expect("the writer ends")
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"two");
}

/// A grant set that cannot be saved is said in its own words: once while
/// proxd runs, and once more when the last tries at the stop are given up.
#[tokio::test]
async fn a_grant_set_that_is_not_saved_is_said_by_name() {
    let log = tempfile::NamedTempFile::new().unwrap();
    // Thread-local, never global (F-51); the writer runs on this thread.
    let _subscriber = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_writer(log.reopen().unwrap())
            .finish(),
    );
    let tries = Arc::new(AtomicUsize::new(0));
    let (installs, installed) = watch::channel(None);
    installs.send_replace(Some(Waiting {
        seq: 1,
        bytes: b"a set".to_vec(),
    }));
    drop(installs);
    let write = {
        let tries = tries.clone();
        move |_: &Path, _: &[u8]| {
            tries.fetch_add(1, Ordering::SeqCst);
            Err(std::io::Error::other("the disk is full"))
        }
    };
    tokio::time::timeout(
        PATIENCE,
        write_installs(
            PathBuf::from("kept"),
            installed,
            RETRY,
            write,
            set_not_saved,
        ),
    )
    .await
    .expect("the writer ends");
    assert_eq!(tries.load(Ordering::SeqCst), 11, "one try and the last ten");
    let said = std::fs::read_to_string(log.path()).unwrap();
    for line in [
        "the installed grant set was not saved; it is in use, and saving it is tried again",
        "proxd stops and the installed grant set was not saved: the next start may use an older \
         one",
    ] {
        assert_eq!(said.matches(line).count(), 1, "{line}: {said}");
    }
    assert!(!said.contains("member list"), "{said}");
}

/// What a start makes of the kept file alone: none, or one whose signature
/// verifies under the key it names, starts. One that cannot be read refuses.
/// One that is read and does not verify (cut short, empty, changed in any one
/// byte, in the bytes that name the root, in the number, or of a format this
/// build does not know) refuses and names the remedy.
#[test]
fn only_an_absent_or_verifying_kept_set_starts_table() {
    let (root, stranger) = (MeshRoot::generate(), MeshRoot::generate());
    let path = Path::new("/s/mesh").join(KEPT_SET_FILE);
    let set_path = Path::new("/elsewhere/the-operators-set.bin");
    let verdict = |read| kept_set_verdict(&path, set_path, read);
    let good = set(&root, 7);

    assert!(
        verdict(Err(std::io::ErrorKind::NotFound.into()))
            .expect("no kept set starts")
            .is_none()
    );
    let unread = format!(
        "{:#}",
        verdict(Err(std::io::ErrorKind::PermissionDenied.into())).unwrap_err()
    );
    assert!(
        unread.starts_with(&format!(
            "read proxd's own copy of the grant set at {} (do not remove it: without it this \
             start cannot tell which grant set is the newest)",
            path.display()
        )),
        "{unread}"
    );
    let kept = verdict(Ok(good.clone()))
        .expect("the root's set starts")
        .expect("and is handed on");
    assert_eq!(kept.bytes, good);
    assert_eq!(kept.signed.seq, 7);
    assert_eq!(kept.signed.authority_key_sec1, root.root_public_sec1());
    // Another root's set starts too: whose it is, is the poller's to say.
    let theirs = verdict(Ok(set(&stranger, 9)))
        .expect("a set that verifies under the key it names starts")
        .expect("and is handed on");
    assert_eq!(
        theirs.signed.authority_key_sec1,
        stranger.root_public_sec1()
    );

    let changed = |change: &dyn Fn(&mut GrantSetPayload)| {
        let mut set = GrantSet::decode(good.as_slice()).expect("decode set");
        let mut payload = GrantSetPayload::decode(set.payload.as_slice()).expect("decode payload");
        change(&mut payload);
        set.payload = payload.encode_to_vec();
        set.encode_to_vec()
    };
    let mut damaged: Vec<(String, Vec<u8>)> = vec![
        ("empty".into(), Vec::new()),
        ("cut short".into(), good[..good.len() - 1].to_vec()),
        (
            "the bytes that name the root".into(),
            changed(&|p| p.authority_key_sec1 = stranger.root_public_sec1()),
        ),
        ("the number".into(), changed(&|p| p.seq = 8)),
        (
            "a format this build does not know".into(),
            changed(&|p| p.format_version += 1),
        ),
    ];
    for at in 0..good.len() {
        let mut flipped = good.clone();
        flipped[at] ^= 1;
        damaged.push((format!("byte {at} changed"), flipped));
    }
    for (case, bytes) in damaged {
        let Err(refused) = verdict(Ok(bytes)) else {
            panic!("{case}: the start went on");
        };
        let refused = refused.to_string();
        let remedy = format!(
            "If this machine ran a newer proxd before, start that one again. Otherwise, in \
             this order: put the newest grant set that the root signed for this seat at {}, \
             remove {}, and start proxd again. Without its copy proxd installs the set it \
             finds there, an older one too: if you are not sure which is the newest, sign a \
             new one first",
            set_path.display(),
            path.display()
        );
        assert!(
            refused.contains("is damaged, or was written by a newer proxd")
                && refused.ends_with(&remedy),
            "{case}: {refused}"
        );
    }
}

/// The boot read is the custody reader's: a kept set that grants another
/// principal refuses the start; in custody, or absent, it does not.
#[cfg(windows)]
#[tokio::test]
async fn a_kept_set_granting_another_principal_refuses_startup() {
    let tmp = tempfile::tempdir().unwrap();
    let state = tmp.path().join("state");
    let account = proxenos_ipc::current_process_user_sid().unwrap();
    proxenos_ipc::create_owner_only_dir(&state, &account).unwrap();
    let mesh = state.join("mesh");
    let set_path = mesh.join("grant-set.bin");
    assert!(
        read_kept_grant_set(&mesh, &set_path)
            .await
            .expect("absent")
            .is_none()
    );
    let kept = mesh.join(KEPT_SET_FILE);
    write_kept(&kept, KEPT_SET_TEMP, &set(&MeshRoot::generate(), 1)).unwrap();
    assert!(
        read_kept_grant_set(&mesh, &set_path)
            .await
            .expect("in custody")
            .is_some()
    );
    let status = std::process::Command::new("icacls")
        .arg(&kept)
        .args(["/grant", "*S-1-1-0:(R)"])
        .stdout(std::process::Stdio::null())
        .status()
        .expect("INSTRUMENT: icacls runs");
    assert!(status.success(), "INSTRUMENT: icacls /grant");
    let refused = format!(
        "{:#}",
        read_kept_grant_set(&mesh, &set_path).await.unwrap_err()
    );
    assert!(
        refused.contains("is not in this daemon's custody") && refused.contains("(S-1-1-0)"),
        "{refused}"
    );
}
