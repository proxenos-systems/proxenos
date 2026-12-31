// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The install's interruptions and its link (plan §B; c2, c3): a join stopped
//! at each point leaves what a later join refuses and a leave cleans; a
//! destination that appears at the link is never replaced; a file system
//! with no hard links refuses by name and never copies.

use super::super::rig::{Rig, tree};
use super::*;

const ALL_POINTS: [Point; 12] = [
    Point::RecordTempWritten,
    Point::Recorded,
    Point::RootTempWritten,
    Point::RootLinked,
    Point::RootMarkTempWritten,
    Point::RootMarked,
    Point::RootTempRemoved,
    Point::SnapshotTempWritten,
    Point::SnapshotLinked,
    Point::InstalledTempWritten,
    Point::Installed,
    Point::SnapshotTempRemoved,
];

/// The stops between a destination's link and its mark in the record: the
/// file is the join's, but the record does not show it, so leave refuses.
const LINKED_NOT_MARKED: [Point; 4] = [
    Point::RootLinked,
    Point::RootMarkTempWritten,
    Point::SnapshotLinked,
    Point::InstalledTempWritten,
];

/// Install `rig`'s plain snapshot with `link` and a stop after `stop_at`
/// (the error stands in for the process dying there: nothing after it runs).
fn install_stopping(
    rig: &Rig,
    stop_at: Option<Point>,
    link: &mut dyn FnMut(&Path, &Path) -> std::io::Result<()>,
) -> Result<()> {
    let paths = Paths::new(&rig.state_dir);
    let mut after = |p: Point| {
        if Some(p) == stop_at {
            Err(std::io::Error::other("stopped here by the test"))
        } else {
            Ok(())
        }
    };
    check_destinations(&paths, &rig.root_pub())?;
    install(
        &paths,
        &rig.root_pub(),
        &rig.plain_snapshot(),
        &rig.me.endpoint_id,
        &mut Seams {
            link,
            write: &mut write_and_sync,
            after: &mut after,
        },
    )
}

fn real_link(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::hard_link(from, to)
}

/// The mesh directory as `proxd identity` leaves it (the keys and the
/// identity file), which a completed leave returns it to.
fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// After a stop at each point but the last: a new join refuses before any change
/// and sends the person to leave, which removes everything the join placed, record
/// last; from the point the record exists on. A stop before the record exists (its
/// temp written, not yet placed) leaves only that temp, holding the join's own first
/// record: leave removes it too. After the last point the join is done, and a new
/// one goes on. A stop
/// between a destination's link and its mark leaves a file the record does
/// not show as the join's: leave refuses, removes nothing, names the by-hand
/// removal (never an operator's file deleted).
#[test]
fn a_join_stopped_at_any_point_is_refused_again_and_cleaned_by_leave() {
    for point in ALL_POINTS {
        let rig = Rig::new();
        let clean = names_in(&rig.mesh());
        let err = install_stopping(&rig, Some(point), &mut real_link).unwrap_err();
        assert!(
            format!("{err:#}").contains("stopped here"),
            "{point:?}: {err:#}"
        );

        let paths = Paths::new(&rig.state_dir);
        let before = tree(&rig.state_dir);
        // In the join's own order.
        let again = match own_install(&paths, &rig.root_pub(), &rig.me.endpoint_id) {
            Ok(false) => check_destinations(&paths, &rig.root_pub()),
            answer => answer.map(|_| ()),
        };
        if point == Point::SnapshotTempRemoved {
            again.expect("a join over a finished one");
        } else {
            let again = format!("{:#}", again.expect_err("a second join"));
            assert!(
                again.contains("run `proxd leave` first"),
                "{point:?}: {again}"
            );
        }
        assert_eq!(
            tree(&rig.state_dir),
            before,
            "{point:?}: the refused join changed something"
        );

        let left = leave(
            &paths,
            proxenos_mesh_cert::VerifierPolicy::AllowDevSoftware,
            crate::join::now_unix(),
        );
        if LINKED_NOT_MARKED.contains(&point) {
            let err = format!("{:#}", left.unwrap_err());
            assert!(
                err.contains("does not show the join placed it"),
                "{point:?}: {err}"
            );
            assert!(
                err.contains("If the join placed it: To remove what is proved to be this join's"),
                "{point:?}: {err}"
            );
            assert_eq!(
                tree(&rig.state_dir),
                before,
                "{point:?}: leave removed something"
            );
            continue;
        }
        left.unwrap_or_else(|e| panic!("{point:?}: leave failed: {e:#}"));
        assert_eq!(
            names_in(&rig.mesh()),
            clean,
            "{point:?}: leave left files behind"
        );
        install_stopping(&rig, None, &mut real_link)
            .unwrap_or_else(|e| panic!("{point:?}: a join after leave failed: {e:#}"));
    }
}

/// A leave stopped part-way (some owned files already gone) runs again: the
/// record outlives every owned deletion and a missing owned file is fine.
#[test]
fn a_repeated_leave_tolerates_owned_files_already_gone() {
    let rig = Rig::new();
    install_stopping(&rig, None, &mut real_link).unwrap();
    let paths = Paths::new(&rig.state_dir);
    std::fs::remove_file(&paths.snapshot).unwrap();
    std::fs::remove_file(&paths.root).unwrap();
    let removed = leave(
        &paths,
        proxenos_mesh_cert::VerifierPolicy::AllowDevSoftware,
        crate::join::now_unix(),
    )
    .unwrap();
    assert_eq!(removed.files, vec![paths.record.clone()]);
}

/// The kept list and the kept grant set beside a joined seat's files, as the
/// daemon leaves them.
fn keep_a_list(rig: &Rig, list: &[u8]) {
    std::fs::write(rig.path(KEPT_LIST_FILE), list).unwrap();
    std::fs::write(rig.path(KEPT_LIST_TEMP), b"a write cut off").unwrap();
    std::fs::write(rig.path(KEPT_SET_FILE), b"the set this seat installed").unwrap();
    std::fs::write(rig.path(KEPT_SET_TEMP), b"a write cut off").unwrap();
}

/// Leave removes proxd's own kept list and kept grant set, and their
/// temporary files, with the join's files. However far it gets, it leaves no
/// root, so no start uses an older list or an older set, whatever the kept
/// ones are worth; and a second leave ends clean.
#[test]
fn leave_removes_the_kept_list_and_a_cut_leave_never_uncovers_the_older_one() {
    let kept: [(&str, Option<&[u8]>); 4] = [
        ("newer", Some(b"newer than snapshot.bin")),
        ("older", Some(b"older than snapshot.bin")),
        ("damaged", Some(b"")),
        ("absent", None),
    ];
    for (case, list) in kept {
        let joined = || {
            let rig = Rig::new();
            let clean = names_in(&rig.mesh());
            install_stopping(&rig, None, &mut real_link).unwrap();
            if let Some(list) = list {
                keep_a_list(&rig, list);
            }
            (rig, clean)
        };
        let (rig, clean) = joined();
        let order = leave_here(&Paths::new(&rig.state_dir)).unwrap().files;
        assert_eq!(names_in(&rig.mesh()), clean, "{case}: left files behind");
        if list.is_some() {
            let at = |name: &str| {
                order
                    .iter()
                    .position(|gone| gone.file_name().unwrap() == name)
                    .unwrap_or_else(|| panic!("{case}: {name} was not removed: {order:?}"))
            };
            for kept in [KEPT_LIST_FILE, KEPT_LIST_TEMP, KEPT_SET_FILE, KEPT_SET_TEMP] {
                assert!(at(ROOT_FILE) < at(kept), "{case}: {kept} before the root");
            }
        }
        install_stopping(&rig, None, &mut real_link).expect("a join after leave");

        for cut in 1..order.len() {
            let (rig, clean) = joined();
            for gone in &order[..cut] {
                std::fs::remove_file(rig.path(gone.file_name().unwrap().to_str().unwrap()))
                    .unwrap();
            }
            let left = names_in(&rig.mesh());
            assert!(
                !rig.path(ROOT_FILE).exists(),
                "{case}: a start could use an older list: {left:?}"
            );
            leave_here(&Paths::new(&rig.state_dir))
                .unwrap_or_else(|e| panic!("{case}: a second leave beside {left:?}: {e:#}"));
            assert_eq!(names_in(&rig.mesh()), clean, "{case}: after {left:?}");
        }
    }
}

/// A link or a folder at either name refuses the whole leave, before anything
/// is removed.
#[test]
fn leave_refuses_a_kept_list_that_is_not_a_regular_file() {
    for name in [KEPT_LIST_FILE, KEPT_LIST_TEMP, KEPT_SET_FILE, KEPT_SET_TEMP] {
        let rig = Rig::new();
        install_stopping(&rig, None, &mut real_link).unwrap();
        std::fs::create_dir(rig.path(name)).unwrap();
        let refuses = |what: &str| {
            let before = tree(&rig.state_dir);
            let err = format!("{:#}", leave_here(&Paths::new(&rig.state_dir)).unwrap_err());
            assert!(err.contains("is not a regular file"), "{what}: {err}");
            assert!(err.contains(name), "{what}: {err}");
            assert_eq!(tree(&rig.state_dir), before, "{what} at {name}");
        };
        refuses("a folder");
        #[cfg(unix)]
        {
            std::fs::remove_dir(rig.path(name)).unwrap();
            std::os::unix::fs::symlink(rig.state_dir.join("nowhere"), rig.path(name)).unwrap();
            refuses("a link");
        }
    }
}

/// A kept list or a kept grant set left behind refuses the next join, naming
/// it: it would count beside the new one. Nothing is changed.
#[test]
fn a_join_refuses_beside_a_kept_list() {
    for (name, what) in [
        (KEPT_LIST_FILE, "member list"),
        (KEPT_LIST_TEMP, "member list"),
        (KEPT_SET_FILE, "grant set"),
        (KEPT_SET_TEMP, "grant set"),
    ] {
        let rig = Rig::new();
        std::fs::write(rig.path(name), b"kept from an earlier mesh").unwrap();
        let before = tree(&rig.state_dir);
        let err = format!(
            "{:#}",
            install_stopping(&rig, None, &mut real_link).unwrap_err()
        );
        assert_eq!(
            err,
            format!(
                "{} is there: a {what} kept from an earlier mesh. Nothing was changed. \
                 Remove it by hand with the daemon stopped, then join again.",
                rig.path(name).display()
            )
        );
        assert_eq!(tree(&rig.state_dir), before);
    }
}

/// Every by-hand text says that the kept list and the kept grant set go with
/// the member list, once and apart from the files proved to be the join's.
#[test]
fn a_by_hand_text_says_the_kept_list_goes_too() {
    let goes_too = "proxd's own copies of the member list and of the grant set, \
                    snapshot.kept.bin and grant-set.kept.bin, go too if you remove the member \
                    list.";
    let rig = Rig::new();
    install_stopping(&rig, Some(Point::RootLinked), &mut real_link).unwrap_err();
    keep_a_list(&rig, b"the newest list");
    let paths = Paths::new(&rig.state_dir);
    let marked = format!("{:#}", leave_here(&paths).unwrap_err());
    std::fs::remove_file(&paths.record).unwrap();
    let no_record = format!("{:#}", leave_here(&paths).unwrap_err());
    for (case, text) in [("a record", &marked), ("no record", &no_record)] {
        assert_eq!(text.matches(goes_too).count(), 1, "{case}: {text}");
        assert!(text.ends_with(goes_too), "{case}: {text}");
    }
    assert!(
        !named(&marked).iter().any(|f| f.contains("kept")),
        "{marked}"
    );
    for kept in [KEPT_LIST_FILE, KEPT_SET_FILE] {
        assert!(rig.path(kept).exists(), "a refused leave keeps {kept}");
    }
}

/// c2: no-replace AT THE LINK. A destination placed after the checks and
/// before the link (a courier, a person) makes the link fail; the file is
/// byte-unchanged and the join stops for leave. Runs on every platform lane.
#[test]
fn a_destination_that_appears_at_the_link_is_never_replaced() {
    for (dest_name, point_after) in [(ROOT_FILE, "root"), (SNAPSHOT_FILE, "snapshot")] {
        let rig = Rig::new();
        let dest = rig.path(dest_name);
        let placed = b"placed by someone else after the join's checks".to_vec();
        let mut link = |from: &Path, to: &Path| {
            if to == dest {
                std::fs::write(to, &placed).unwrap();
            }
            std::fs::hard_link(from, to)
        };
        let err = format!("{:#}", install_stopping(&rig, None, &mut link).unwrap_err());
        assert!(
            err.contains("appeared while this join was installing"),
            "{point_after}: {err}"
        );
        assert!(err.contains("proxd leave"), "{err}");
        assert_eq!(
            std::fs::read(&dest).unwrap(),
            placed,
            "{point_after}: replaced"
        );
        let record = std::fs::read_to_string(rig.path(RECORD_FILE)).unwrap();
        assert!(record.contains("\"installing\""), "{record}");
    }
}

/// c3: a file system with no hard links refuses the join by name at its
/// FIRST link (on Unix, the install record's) and never falls back to a rename
/// or a copy: nothing is left, so there is nothing for leave to clean. The
/// link's failure is injected: no test lane mounts a FAT or exFAT volume
/// unprivileged, so the real file system's error arm is the same code with
/// a different `ErrorKind`.
#[cfg(unix)]
#[test]
fn no_hard_links_refuses_by_name_and_never_copies() {
    let rig = Rig::new();
    let before = tree(&rig.state_dir);
    let mut link = |_: &Path, _: &Path| -> std::io::Result<()> {
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
    };
    let err = format!("{:#}", install_stopping(&rig, None, &mut link).unwrap_err());
    assert!(err.contains("needs a file system with hard links"), "{err}");
    assert!(
        err.contains(RECORD_FILE),
        "not refused at the first link: {err}"
    );
    assert!(
        !rig.path(RECORD_FILE).exists(),
        "fell back to a rename or a copy"
    );
    assert!(!rig.path(ROOT_FILE).exists());
    assert!(!rig.path(SNAPSHOT_FILE).exists());
    assert_eq!(tree(&rig.state_dir), before, "the refused join left a file");
}

/// c3 on Windows: the first record goes in by a rename, not a link (owed
/// t13/156), so with every link failing the join is refused at the root key's.
/// Its record and the root key's temp are all it leaves, no trust file is
/// placed by other means, and leave removes both. The link's failure is
/// injected. By reading, not measured, FAT and exFAT are refused earlier on
/// Windows, when the join checks the state directory's owner and access list.
#[cfg(windows)]
#[test]
fn no_hard_links_on_windows_refuses_at_the_root_key_and_leave_cleans() {
    let rig = Rig::new();
    let clean = names_in(&rig.mesh());
    let mut link = |_: &Path, _: &Path| -> std::io::Result<()> {
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
    };
    let err = format!("{:#}", install_stopping(&rig, None, &mut link).unwrap_err());
    assert!(err.contains("needs a file system with hard links"), "{err}");
    assert!(
        err.contains(ROOT_TEMP),
        "not refused at the root key: {err}"
    );
    assert!(err.contains("run `proxd leave`"), "{err}");
    let mut left = clean.clone();
    left.extend([RECORD_FILE.to_string(), ROOT_TEMP.to_string()]);
    left.sort();
    assert_eq!(names_in(&rig.mesh()), left);

    leave_here(&Paths::new(&rig.state_dir)).expect("leave after the refused link");
    assert_eq!(names_in(&rig.mesh()), clean, "leave left files behind");
}

/// The first record's rename, failing other than on a taken name (here its
/// temp is gone), names the rename and never blames hard links.
#[cfg(windows)]
#[test]
fn a_first_record_that_cannot_be_renamed_says_so() {
    let rig = Rig::new();
    let paths = Paths::new(&rig.state_dir);
    let clean = names_in(&rig.mesh());
    let mut after = |p: Point| {
        if p == Point::RecordTempWritten {
            std::fs::remove_file(&paths.record_temp)?;
        }
        Ok(())
    };
    let err = install(
        &paths,
        &rig.root_pub(),
        &rig.plain_snapshot(),
        &rig.me.endpoint_id,
        &mut Seams {
            link: &mut real_link,
            write: &mut write_and_sync,
            after: &mut after,
        },
    )
    .unwrap_err();
    let err = format!("{err:#}");
    let step = format!(
        "rename {} to {}",
        paths.record_temp.display(),
        paths.record.display()
    );
    assert!(err.contains(&step), "{err}");
    assert!(!err.contains("hard links"), "{err}");
    assert_eq!(names_in(&rig.mesh()), clean, "the refused join left a file");
}

/// Custody from creation: every file the join writes is owner-only (Unix
/// 0600). Windows' DACL is judged by the daemon's own reader in the
/// end-to-end pin (a real proxd loads what the join installed).
#[cfg(unix)]
#[test]
fn every_installed_file_is_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let rig = Rig::new();
    install_stopping(&rig, None, &mut real_link).unwrap();
    for name in [ROOT_FILE, SNAPSHOT_FILE, RECORD_FILE] {
        let mode = std::fs::metadata(rig.path(name))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "{name}: {mode:o}");
    }
}

/// A record that names other destinations, or has an unknown version, is
/// refused: leave never follows it.
#[test]
fn leave_never_follows_a_record_it_did_not_write() {
    let rig = Rig::new();
    install_stopping(&rig, None, &mut real_link).unwrap();
    let paths = Paths::new(&rig.state_dir);
    let good = std::fs::read_to_string(&paths.record).unwrap();
    for bad in [
        good.replace("mesh/snapshot.bin\"", "../elsewhere/snapshot.bin\""),
        good.replace("\"version\":2", "\"version\":3"),
        good.replace("\"state\"", "\"extra\":0,\"state\""),
        "not json".to_string(),
    ] {
        assert_ne!(bad, good);
        std::fs::write(&paths.record, &bad).unwrap();
        let before = tree(&rig.state_dir);
        let err = format!(
            "{:#}",
            leave(
                &paths,
                proxenos_mesh_cert::VerifierPolicy::AllowDevSoftware,
                crate::join::now_unix()
            )
            .unwrap_err()
        );
        assert!(err.contains("removes nothing"), "{err}");
        assert_eq!(tree(&rig.state_dir), before);
    }
}

/// A symlink at a destination counts as present, dangling or not: the join
/// refuses before writing anything, and the link is left as it was.
#[cfg(unix)]
#[test]
fn a_symlink_at_a_destination_counts_as_present_and_is_kept() {
    for name in [RECORD_FILE, ROOT_FILE, SNAPSHOT_FILE] {
        let rig = Rig::new();
        let at = rig.path(name);
        std::os::unix::fs::symlink(rig.state_dir.join("nowhere"), &at).unwrap();
        let before = tree(&rig.state_dir);
        let err = format!(
            "{:#}",
            install_stopping(&rig, None, &mut real_link).unwrap_err()
        );
        assert!(err.contains("already present"), "{name}: {err}");
        assert!(
            !err.contains("proxd leave"),
            "{name}: sends a person to leave: {err}"
        );
        assert!(
            std::fs::symlink_metadata(&at)
                .unwrap()
                .file_type()
                .is_symlink(),
            "{name}"
        );
        assert_eq!(tree(&rig.state_dir), before, "{name}");
    }
}

/// A record written after the checks (by someone else) is never overwritten
/// by the join's first record: the join stops and names it.
#[test]
fn a_record_written_after_the_checks_is_never_overwritten() {
    let rig = Rig::new();
    let paths = Paths::new(&rig.state_dir);
    check_destinations(&paths, &rig.root_pub()).unwrap();
    std::fs::write(&paths.record, b"someone else's").unwrap();
    let err = Seams::real(|seams| {
        install(
            &paths,
            &rig.root_pub(),
            &rig.plain_snapshot(),
            &rig.me.endpoint_id,
            seams,
        )
    })
    .unwrap_err();
    assert!(
        format!("{err:#}").contains("appeared after this join's checks"),
        "{err:#}"
    );
    assert_eq!(std::fs::read(&paths.record).unwrap(), b"someone else's");
    assert!(!paths.record_temp.exists(), "the record's temp was left");
    assert!(!paths.root.exists() && !paths.snapshot.exists());
}

/// #1: a destination present after the join's link to it failed (an equal
/// root, or a verifying snapshot, placed there meanwhile) is not the join's:
/// leave refuses the whole command, keeps the record, and deletes nothing.
#[test]
fn leave_keeps_a_destination_the_join_did_not_link() {
    for name in [ROOT_FILE, SNAPSHOT_FILE] {
        let rig = Rig::new();
        let dest = rig.path(name);
        let bytes = if name == ROOT_FILE {
            rig.root_pub()
        } else {
            rig.plain_snapshot()
        };
        let mut link = |from: &Path, to: &Path| {
            if to == dest {
                std::fs::write(to, &bytes).unwrap();
            }
            std::fs::hard_link(from, to)
        };
        install_stopping(&rig, None, &mut link).unwrap_err();
        let before = tree(&rig.state_dir);
        let err = format!(
            "{:#}",
            leave(
                &Paths::new(&rig.state_dir),
                proxenos_mesh_cert::VerifierPolicy::AllowDevSoftware,
                crate::join::now_unix(),
            )
            .unwrap_err()
        );
        assert!(
            err.contains("does not show the join placed it"),
            "{name}: {err}"
        );
        assert_eq!(
            std::fs::read(&dest).unwrap(),
            bytes,
            "{name}: deleted or changed"
        );
        // Both ways, and the "another program" way never names the file kept.
        let (joins, other) = err.split_once("If another program placed it:").unwrap();
        assert!(
            joins.contains("If the join placed it: To remove what is proved to be this join's"),
            "{name}: {err}"
        );
        assert!(other.contains("keep it"), "{name}: {err}");
        assert!(
            !named(other).contains(&format!("{dest:?}")),
            "{name}: told to delete a file that may be another program's: {other}"
        );
        assert!(other.contains(RECORD_FILE), "{name}: {other}");
        assert_eq!(
            tree(&rig.state_dir),
            before,
            "{name}: leave removed something"
        );
    }
}

/// A record without the per-destination marks ("installed" with nothing
/// marked) claims no destination: it is not one of the records this build
/// writes, and leave refuses, removing nothing.
#[test]
fn a_record_without_marks_claims_no_destination() {
    let rig = Rig::new();
    install_stopping(&rig, None, &mut real_link).unwrap();
    let paths = Paths::new(&rig.state_dir);
    let marked = std::fs::read_to_string(&paths.record).unwrap();
    let unmarked = marked.replace(",\"linked\":true", "");
    assert!(!unmarked.contains("linked"), "{unmarked}");
    std::fs::write(&paths.record, &unmarked).unwrap();
    let before = tree(&rig.state_dir);
    let err = format!(
        "{:#}",
        leave(
            &paths,
            proxenos_mesh_cert::VerifierPolicy::AllowDevSoftware,
            crate::join::now_unix(),
        )
        .unwrap_err()
    );
    assert!(
        err.contains("state and marks are not a combination this build writes"),
        "{err}"
    );
    assert_eq!(tree(&rig.state_dir), before);
}

/// #6: a join stopped before its first record was placed left only that
/// record's temp, holding the join's own first record (this build's format,
/// "installing", nothing marked): leave removes it and nothing else, and a
/// join runs again.
#[test]
fn a_lone_first_record_temp_is_cleaned_by_leave() {
    let rig = Rig::new();
    install_stopping(&rig, Some(Point::RecordTempWritten), &mut real_link).unwrap_err();
    let paths = Paths::new(&rig.state_dir);
    let again = format!(
        "{:#}",
        check_destinations(&paths, &rig.root_pub()).unwrap_err()
    );
    assert!(again.contains("run `proxd leave` first"), "{again}");
    let removed = leave(
        &paths,
        proxenos_mesh_cert::VerifierPolicy::AllowDevSoftware,
        crate::join::now_unix(),
    )
    .expect("leave cleans the stranded temp");
    assert_eq!(removed.files, vec![paths.record_temp.clone()]);
    install_stopping(&rig, None, &mut real_link).expect("a join after leave");
}

/// #6: a lone temp at the record's temp name that is NOT the join's first
/// record (here, not a record at all) is never removed: leave refuses with
/// the by-hand removal, and the join refuses as for any present file.
#[test]
fn a_lone_record_temp_that_is_not_the_joins_is_left() {
    let rig = Rig::new();
    let paths = Paths::new(&rig.state_dir);
    std::fs::write(&paths.record_temp, b"someone else's").unwrap();
    let before = tree(&rig.state_dir);
    let again = format!(
        "{:#}",
        check_destinations(&paths, &rig.root_pub()).unwrap_err()
    );
    assert!(again.contains("already present"), "{again}");
    let err = format!(
        "{:#}",
        leave(
            &paths,
            proxenos_mesh_cert::VerifierPolicy::AllowDevSoftware,
            crate::join::now_unix(),
        )
        .unwrap_err()
    );
    assert!(err.contains("has no join record"), "{err}");
    assert_eq!(tree(&rig.state_dir), before);
}

/// #6, every record write: a temp beside an existing record is removed by
/// leave only when it holds a record this build writes (a join stopped
/// mid-rewrite); anything else refuses the whole leave first.
#[test]
fn a_temp_beside_the_record_is_judged_by_its_content() {
    let rig = Rig::new();
    install_stopping(&rig, None, &mut real_link).unwrap();
    let paths = Paths::new(&rig.state_dir);
    let leave_now = || {
        leave(
            &paths,
            proxenos_mesh_cert::VerifierPolicy::AllowDevSoftware,
            crate::join::now_unix(),
        )
    };
    std::fs::write(&paths.record_temp, b"someone else's").unwrap();
    let before = tree(&rig.state_dir);
    let err = format!("{:#}", leave_now().unwrap_err());
    assert!(
        err.contains("is not a join record this build wrote"),
        "{err}"
    );
    assert_eq!(
        tree(&rig.state_dir),
        before,
        "a refused leave removed something"
    );
    std::fs::copy(&paths.record, &paths.record_temp).unwrap();
    let removed = leave_now().expect("a temp holding the join's record is removed");
    assert!(removed.files.contains(&paths.record_temp), "{removed:?}");
    assert!(!paths.record_temp.exists() && !paths.record.exists());
}

fn leave_here(paths: &Paths) -> Result<Removed> {
    leave(
        paths,
        proxenos_mesh_cert::VerifierPolicy::AllowDevSoftware,
        crate::join::now_unix(),
    )
}

/// 2a: this build always writes a 65-byte root and a 32-byte endpoint, so a
/// record (or temp) without them is not the join's: a lone hollow temp is
/// kept, and a hollow record refuses leave with nothing removed.
#[test]
fn a_record_without_a_whole_root_and_endpoint_is_not_the_joins() {
    let rig = Rig::new();
    let paths = Paths::new(&rig.state_dir);
    let hollow = r#"{"version":2,"state":"installing","root_pub_hex":"","endpoint_id_hex":"","record_temp":"mesh/join-install.json.tmp","files":[{"path":"mesh/root-pub.sec1","temp":"mesh/root-pub.sec1.join-tmp"},{"path":"mesh/snapshot.bin","temp":"mesh/snapshot.bin.join-tmp"}]}"#;
    std::fs::write(&paths.record_temp, hollow).unwrap();
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(err.contains("has no join record"), "{err}");
    assert!(paths.record_temp.exists(), "a hollow temp was deleted");
    std::fs::remove_file(&paths.record_temp).unwrap();
    std::fs::write(&paths.record, hollow).unwrap();
    let before = tree(&rig.state_dir);
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(
        err.contains("root key or endpoint id is malformed"),
        "{err}"
    );
    assert_eq!(tree(&rig.state_dir), before);
    std::fs::remove_file(&paths.record).unwrap();

    // Each half of the shape check on its own (rr-856-sr2a-1).
    let shaped = |root: &str, endpoint: &str| {
        format!(
            r#"{{"version":2,"state":"installing","root_pub_hex":"{root}","endpoint_id_hex":"{endpoint}","record_temp":"mesh/join-install.json.tmp","files":[{{"path":"mesh/root-pub.sec1","temp":"mesh/root-pub.sec1.join-tmp"}},{{"path":"mesh/snapshot.bin","temp":"mesh/snapshot.bin.join-tmp"}}]}}"#
        )
    };
    let mine = proxenos_types::hex(&rig.me.endpoint_id);
    let whole_root = proxenos_types::hex(&rig.root_pub());
    // the root half, lone-temp path: THIS machine's endpoint, an empty root
    std::fs::write(&paths.record_temp, shaped("", &mine)).unwrap();
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(err.contains("has no join record"), "{err}");
    assert!(
        paths.record_temp.exists(),
        "a temp with no root was deleted"
    );
    std::fs::remove_file(&paths.record_temp).unwrap();
    // the root half, record path: a whole endpoint, a short root
    std::fs::write(&paths.record, shaped("04abcd", &mine)).unwrap();
    let before = tree(&rig.state_dir);
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(
        err.contains("root key or endpoint id is malformed"),
        "root half: {err}"
    );
    assert_eq!(tree(&rig.state_dir), before);
    // the endpoint half: a whole root, a short endpoint, this machine's key present
    std::fs::write(&paths.record, shaped(&whole_root, "abcd")).unwrap();
    let before = tree(&rig.state_dir);
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(
        err.contains("root key or endpoint id is malformed"),
        "endpoint half: {err}"
    );
    assert_eq!(tree(&rig.state_dir), before);
}

/// 2b: a temp beside the record is the join's only if it names the record's
/// own root and endpoint.
#[test]
fn a_temp_beside_the_record_must_name_its_root_and_endpoint() {
    let rig = Rig::new();
    install_stopping(&rig, None, &mut real_link).unwrap();
    let paths = Paths::new(&rig.state_dir);
    let record = std::fs::read_to_string(&paths.record).unwrap();
    let other_root =
        proxenos_types::hex(&proxenos_mesh_cert::MeshRoot::generate().root_public_sec1());
    let mine = proxenos_types::hex(&rig.root_pub());
    std::fs::write(&paths.record_temp, record.replace(&mine, &other_root)).unwrap();
    let before = tree(&rig.state_dir);
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(
        err.contains("is not a join record this build wrote"),
        "{err}"
    );
    assert_eq!(tree(&rig.state_dir), before);
}

/// 2c: a record naming another endpoint (another seat's of the same mesh,
/// or this machine's before its key was replaced) is not this machine's:
/// leave refuses with the by-hand removal and removes nothing.
#[test]
fn leave_refuses_a_record_that_is_not_this_machines() {
    let rig = Rig::new();
    install_stopping(&rig, None, &mut real_link).unwrap();
    let paths = Paths::new(&rig.state_dir);
    let record = std::fs::read_to_string(&paths.record).unwrap();
    let mine = proxenos_types::hex(&rig.me.endpoint_id);
    let other = proxenos_types::hex(&super::super::rig::Member::other(1).endpoint_id);
    std::fs::write(&paths.record, record.replace(&mine, &other)).unwrap();
    let before = tree(&rig.state_dir);
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(err.contains("names a different endpoint id"), "{err}");
    assert!(
        err.contains("Nothing here is proved to be this join's"),
        "{err}"
    );
    assert!(named(&err).is_empty(), "{err}");
    assert_eq!(tree(&rig.state_dir), before);
}

/// Condition (a): with this machine's transport key absent, leave cannot
/// prove the record is this machine's: it refuses with the by-hand removal.
#[test]
fn leave_refuses_when_this_machines_key_cannot_be_read() {
    let rig = Rig::new();
    install_stopping(&rig, None, &mut real_link).unwrap();
    let paths = Paths::new(&rig.state_dir);
    std::fs::remove_file(rig.path("transport.key")).unwrap();
    let before = tree(&rig.state_dir);
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(err.contains("could not be read"), "{err}");
    assert!(
        err.contains("Nothing here is proved to be this join's"),
        "{err}"
    );
    assert!(named(&err).is_empty(), "{err}");
    assert_eq!(tree(&rig.state_dir), before);
}

/// 3: a file at a trust-file temp name is the join's only by its content;
/// a foreign one, at either temp name, refuses the whole leave and is kept.
#[test]
fn leave_keeps_a_foreign_file_at_a_temp_name() {
    for name in [ROOT_TEMP, SNAPSHOT_TEMP] {
        let rig = Rig::new();
        install_stopping(&rig, Some(Point::Recorded), &mut real_link).unwrap_err();
        let paths = Paths::new(&rig.state_dir);
        std::fs::write(rig.path(name), b"someone else's").unwrap();
        let before = tree(&rig.state_dir);
        let err = format!("{:#}", leave_here(&paths).unwrap_err());
        assert!(
            err.contains("does not hold what this machine's join wrote there"),
            "{name}: {err}"
        );
        assert_eq!(tree(&rig.state_dir), before, "{name}");
    }
}

/// Condition (c): the snapshot temp is judged under the RECORDED root: a
/// snapshot signed by another root, verifying under its own, is refused.
#[test]
fn a_snapshot_temp_signed_by_another_root_is_refused() {
    let rig = Rig::new();
    install_stopping(&rig, Some(Point::Recorded), &mut real_link).unwrap_err();
    let paths = Paths::new(&rig.state_dir);
    let other = proxenos_mesh_cert::MeshRoot::generate();
    let foreign = super::super::rig::snapshot_under(&other, std::slice::from_ref(&rig.me), &[]);
    std::fs::write(rig.path(SNAPSHOT_TEMP), &foreign).unwrap();
    let before = tree(&rig.state_dir);
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(
        err.contains("does not hold what this machine's join wrote there"),
        "{err}"
    );
    assert_eq!(tree(&rig.state_dir), before);
}

/// 3: a directory at one temp name refuses before ANY removal (no partial
/// leave: the other temp is still there).
#[test]
fn a_directory_at_a_temp_name_refuses_before_any_removal() {
    let rig = Rig::new();
    install_stopping(&rig, Some(Point::RootTempWritten), &mut real_link).unwrap_err();
    let paths = Paths::new(&rig.state_dir);
    std::fs::create_dir(rig.path(SNAPSHOT_TEMP)).unwrap();
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(err.contains("is not a regular file"), "{err}");
    assert!(
        rig.path(ROOT_TEMP).exists(),
        "the root temp was removed first"
    );
    assert!(paths.record.exists());
}

/// 5: leave judges each name as itself: a dangling link at a marked root, a
/// link to a valid record, and a dangling link at the record's name each
/// refuse with nothing removed; the links are left as they were.
#[cfg(unix)]
#[test]
fn leave_never_follows_a_link_at_any_name() {
    let link_at = |rig: &Rig, name: &str, to: &Path| {
        std::os::unix::fs::symlink(to, rig.path(name)).unwrap();
    };
    // a dangling link where a marked root was
    let rig = Rig::new();
    install_stopping(&rig, None, &mut real_link).unwrap();
    std::fs::remove_file(rig.path(ROOT_FILE)).unwrap();
    link_at(&rig, ROOT_FILE, &rig.state_dir.join("nowhere"));
    // a link to a valid copy of the record
    let rig2 = Rig::new();
    install_stopping(&rig2, None, &mut real_link).unwrap();
    let copy = rig2.state_dir.join("record-copy.json");
    std::fs::rename(rig2.path(RECORD_FILE), &copy).unwrap();
    link_at(&rig2, RECORD_FILE, &copy);
    // a dangling record link beside the join's own lone first-record temp
    let rig3 = Rig::new();
    install_stopping(&rig3, Some(Point::RecordTempWritten), &mut real_link).unwrap_err();
    link_at(&rig3, RECORD_FILE, &rig3.state_dir.join("nowhere"));
    for (case, rig) in [("root", &rig), ("record", &rig2), ("lone temp", &rig3)] {
        let paths = Paths::new(&rig.state_dir);
        let before = tree(&rig.state_dir);
        let err = format!("{:#}", leave_here(&paths).unwrap_err());
        assert!(err.contains("is not a regular file"), "{case}: {err}");
        assert_eq!(tree(&rig.state_dir), before, "{case}");
    }
}

/// The files a by-hand text names for deletion (after its first " delete ",
/// up to the [mesh] sentence), whole paths; none when it names none.
fn named(text: &str) -> Vec<String> {
    let Some((_, list)) = text.split_once(" delete ") else {
        return Vec::new();
    };
    let list = list.split(". Then").next().unwrap();
    let list = list.split(". If another program").next().unwrap();
    let list = list.split(". proxd's own copies").next().unwrap();
    list.split(", ").map(str::to_string).collect()
}

/// 10: the by-hand text names only files proved to be the join's. With the
/// root linked but not yet marked (the join stopped there) and a snapshot
/// another program supplied, "If the join placed it" names the root, the
/// record and the root's temp, and never that snapshot.
#[test]
fn by_hand_names_only_the_joins_proved_files() {
    let rig = Rig::new();
    install_stopping(&rig, Some(Point::RootLinked), &mut real_link).unwrap_err();
    let paths = Paths::new(&rig.state_dir);
    std::fs::write(&paths.snapshot, b"another program's").unwrap();
    let before = tree(&rig.state_dir);
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    let (joins, other) = err.split_once("If another program placed it:").unwrap();
    let joins = named(joins.split_once("If the join placed it:").unwrap().1);
    let mut want = vec![
        format!("{:?}", paths.record),
        format!("{:?}", rig.path(ROOT_TEMP)),
        format!("{:?}", paths.root),
    ];
    want.sort();
    let mut got = joins.clone();
    got.sort();
    assert_eq!(got, want, "{err}");
    assert!(
        !named(other).contains(&format!("{:?}", paths.root)),
        "{other}"
    );
    assert!(
        !named(other).contains(&format!("{:?}", paths.snapshot)),
        "{other}"
    );
    assert_eq!(tree(&rig.state_dir), before);
}

/// A record's own text is never printed: serde's error would quote an
/// unknown field's name, which the record chose (here with a line break and
/// an instruction), before the record is proved this machine's.
#[test]
fn a_records_own_text_is_never_printed() {
    let rig = Rig::new();
    let paths = Paths::new(&rig.state_dir);
    let mine = proxenos_types::hex(&rig.me.endpoint_id);
    let root = proxenos_types::hex(&rig.root_pub());
    let record = format!(
        r#"{{"version":2,"state":"installed","root_pub_hex":"{root}","endpoint_id_hex":"{mine}","record_temp":"mesh/join-install.json.tmp","files":[{{"path":"mesh/root-pub.sec1","temp":"mesh/root-pub.sec1.join-tmp","linked":true}},{{"path":"mesh/snapshot.bin","temp":"mesh/snapshot.bin.join-tmp","linked":true}}],"x\nNOW DELETE transport.key":1}}"#
    );
    std::fs::write(&paths.record, record).unwrap();
    let before = tree(&rig.state_dir);
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(
        err.contains("is not a join record this build reads"),
        "{err}"
    );
    assert!(!err.contains("NOW DELETE"), "{err}");
    assert_eq!(tree(&rig.state_dir), before);
}

/// A record's hex is hex digits only: the recorded root spelled with a `+`
/// (which a radix parse alone takes, "+4" for 0x04) is not the join's.
#[test]
fn a_record_spelled_with_a_plus_is_not_the_joins() {
    let rig = Rig::new();
    let paths = Paths::new(&rig.state_dir);
    let mine = proxenos_types::hex(&rig.me.endpoint_id);
    let root = format!("+4{}", &proxenos_types::hex(&rig.root_pub())[2..]);
    let record = format!(
        r#"{{"version":2,"state":"installing","root_pub_hex":"{root}","endpoint_id_hex":"{mine}","record_temp":"mesh/join-install.json.tmp","files":[{{"path":"mesh/root-pub.sec1","temp":"mesh/root-pub.sec1.join-tmp"}},{{"path":"mesh/snapshot.bin","temp":"mesh/snapshot.bin.join-tmp"}}]}}"#
    );
    std::fs::write(&paths.record, record).unwrap();
    let before = tree(&rig.state_dir);
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(
        err.contains("root key or endpoint id is malformed"),
        "{err}"
    );
    assert_eq!(tree(&rig.state_dir), before);
}

/// A record with the given state, root, endpoint and marks, in this build's
/// format and default names.
fn record_with(
    state: &str,
    root: &str,
    endpoint: &str,
    root_linked: bool,
    snap_linked: bool,
) -> String {
    format!(
        r#"{{"version":2,"state":"{state}","root_pub_hex":"{root}","endpoint_id_hex":"{endpoint}","record_temp":"mesh/join-install.json.tmp","files":[{{"path":"mesh/root-pub.sec1","temp":"mesh/root-pub.sec1.join-tmp","linked":{root_linked}}},{{"path":"mesh/snapshot.bin","temp":"mesh/snapshot.bin.join-tmp","linked":{snap_linked}}}]}}"#
    )
}

/// 3a: a record's root is one the join verified a snapshot under, so it
/// parses as a P-256 key: a lone first-record temp naming this machine with
/// 65 zero bytes as its root is not the join's, and is kept.
#[test]
fn a_lone_temp_whose_root_is_no_key_is_kept() {
    let rig = Rig::new();
    let paths = Paths::new(&rig.state_dir);
    let mine = proxenos_types::hex(&rig.me.endpoint_id);
    std::fs::write(
        &paths.record_temp,
        record_with("installing", &"00".repeat(65), &mine, false, false),
    )
    .unwrap();
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(err.contains("has no join record"), "{err}");
    assert!(
        paths.record_temp.exists(),
        "a temp whose root is no key was deleted"
    );
}

/// 3b: the install makes only three records (nothing marked; the root
/// marked; installed with both marked): a record marking the snapshot but
/// not the root is not the join's, and leave removes nothing.
#[test]
fn a_record_the_writer_never_makes_is_not_the_joins() {
    let rig = Rig::new();
    let paths = Paths::new(&rig.state_dir);
    let mine = proxenos_types::hex(&rig.me.endpoint_id);
    let root = proxenos_types::hex(&rig.root_pub());
    std::fs::write(&paths.snapshot, rig.plain_snapshot()).unwrap();
    std::fs::write(
        &paths.record,
        record_with("installing", &root, &mine, false, true),
    )
    .unwrap();
    let before = tree(&rig.state_dir);
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(
        err.contains("state and marks are not a combination this build writes"),
        "{err}"
    );
    assert_eq!(tree(&rig.state_dir), before);
}

/// 4: a temp beside the record is the record's own or its next step, never
/// an earlier one: an installing, unmarked temp beside an installed record
/// (restored, say) is refused, and nothing is removed.
#[test]
fn an_earlier_temp_beside_the_record_is_refused() {
    let rig = Rig::new();
    install_stopping(&rig, None, &mut real_link).unwrap();
    let paths = Paths::new(&rig.state_dir);
    let mine = proxenos_types::hex(&rig.me.endpoint_id);
    let root = proxenos_types::hex(&rig.root_pub());
    std::fs::write(
        &paths.record_temp,
        record_with("installing", &root, &mine, false, false),
    )
    .unwrap();
    let before = tree(&rig.state_dir);
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(
        err.contains("is not a join record this build wrote"),
        "{err}"
    );
    assert_eq!(tree(&rig.state_dir), before);

    // Nor more than one step AHEAD: the join stopped at its first record
    // (nothing marked), and beside it an installed temp with both marked,
    // which no single rewrite of that record writes.
    let rig = Rig::new();
    install_stopping(&rig, Some(Point::Recorded), &mut real_link).unwrap_err();
    let paths = Paths::new(&rig.state_dir);
    std::fs::write(
        &paths.record_temp,
        record_with("installed", &root_of(&rig), &mine_of(&rig), true, true),
    )
    .unwrap();
    let before = tree(&rig.state_dir);
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(
        err.contains("is not a join record this build wrote"),
        "{err}"
    );
    assert_eq!(tree(&rig.state_dir), before);
}

fn root_of(rig: &Rig) -> String {
    proxenos_types::hex(&rig.root_pub())
}

fn mine_of(rig: &Rig) -> String {
    proxenos_types::hex(&rig.me.endpoint_id)
}

/// 5: the mesh folder is judged as itself: with this seat's `mesh` a link
/// to another seat's restored mesh folder (a whole, valid join there), leave
/// refuses and that folder is unchanged; this machine's key read through
/// the link would otherwise vouch for the other seat's record.
#[cfg(unix)]
#[test]
fn leave_never_follows_a_linked_mesh_folder() {
    let here = Rig::new();
    let there = Rig::new();
    install_stopping(&there, None, &mut real_link).unwrap();
    let there_mesh = there.state_dir.join("mesh");
    let before = tree(&there_mesh);
    let here_mesh = here.state_dir.join("mesh");
    std::fs::rename(&here_mesh, here.state_dir.join("mesh-saved")).unwrap();
    std::os::unix::fs::symlink(&there_mesh, &here_mesh).unwrap();
    let err = format!(
        "{:#}",
        leave_here(&Paths::new(&here.state_dir)).unwrap_err()
    );
    assert!(err.contains("is a link or not a directory"), "{err}");
    assert_eq!(tree(&there_mesh), before);
    // After the exclusion prepared the state directory: only what is true then.
    assert!(
        err.contains("so nothing was installed or removed:"),
        "{err}"
    );
}

/// 6: a name whose lookup fails for any reason but "absent" refuses, naming
/// it, before anything is read or removed. The failure here is a mesh folder
/// without search permission (the lookup and every later read fail alike);
/// the case it guards, a lookup that fails while a later read succeeds,
/// needs an OS fault, so this pins the refusal, not that path.
#[cfg(unix)]
#[test]
fn a_name_that_cannot_be_looked_up_refuses_naming_it() {
    use std::os::unix::fs::PermissionsExt;
    let rig = Rig::new();
    install_stopping(&rig, None, &mut real_link).unwrap();
    let paths = Paths::new(&rig.state_dir);
    let mesh = rig.state_dir.join("mesh");
    std::fs::set_permissions(&mesh, std::fs::Permissions::from_mode(0o600)).unwrap();
    let left = leave_here(&paths);
    // Restored before asserting, so the rig's directory can be read and removed.
    std::fs::set_permissions(&mesh, std::fs::Permissions::from_mode(0o700)).unwrap();
    let err = format!("{:#}", left.unwrap_err());
    let want = format!("could not check {:?}", paths.record);
    assert!(err.contains(&want), "{err}");
    assert!(paths.record.exists() && paths.root.exists() && paths.snapshot.exists());
}

/// 7: an unmarked root whose bytes differ from the recorded root cannot be
/// the join's, so it is never offered for removal, even conditionally: the
/// join stopped at its first record, another root placed at the
/// destination; leave says to keep it, and names only the proved files.
#[test]
fn a_different_unmarked_root_is_never_offered_as_the_joins() {
    let rig = Rig::new();
    install_stopping(&rig, Some(Point::Recorded), &mut real_link).unwrap_err();
    let paths = Paths::new(&rig.state_dir);
    std::fs::write(
        &paths.root,
        proxenos_mesh_cert::MeshRoot::generate().root_public_sec1(),
    )
    .unwrap();
    let before = tree(&rig.state_dir);
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(!err.contains("If the join placed it"), "{err}");
    assert!(
        err.contains("so the join did not place it: keep it"),
        "{err}"
    );
    assert!(!named(&err).contains(&format!("{:?}", paths.root)), "{err}");
    assert_eq!(tree(&rig.state_dir), before);
}

/// 8b: each path in the by-hand list is quoted, so a state directory whose
/// name holds ", " cannot make one proved path read as two.
#[test]
fn a_listed_path_is_quoted() {
    let paths = Paths::new(std::path::Path::new("/work/seat, backup"));
    let text = paths.by_hand(&[&paths.record]);
    assert!(
        text.contains(&format!("delete {:?}", paths.record)),
        "{text}"
    );
    assert!(!text.contains("delete /work/seat, backup"), "{text}");
}

/// 5 (the last outside read): with no record, a temp that might be this
/// machine's first record cannot be judged without this machine's key; the
/// refusal names the key, not only the absent record, and nothing changes.
#[test]
fn a_lone_temp_with_the_key_unreadable_names_the_key() {
    let rig = Rig::new();
    install_stopping(&rig, Some(Point::RecordTempWritten), &mut real_link).unwrap_err();
    let paths = Paths::new(&rig.state_dir);
    assert!(paths.record_temp.exists() && !paths.record.exists());
    std::fs::remove_file(rig.path("transport.key")).unwrap();
    let before = tree(&rig.state_dir);
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(err.contains("transport key"), "{err}");
    assert!(err.contains("could not be read"), "{err}");
    assert_eq!(tree(&rig.state_dir), before);
}

/// 6a (the last outside read): the join marks the root before it starts
/// placing the snapshot, so with the root unmarked a snapshot at the
/// destination cannot be the join's: stopped at the first record, a valid
/// snapshot placed by someone else and no root; leave says keep it, never
/// "If the join placed it", and names no snapshot for removal.
#[test]
fn a_snapshot_the_join_cannot_have_placed_is_never_offered() {
    let rig = Rig::new();
    install_stopping(&rig, Some(Point::Recorded), &mut real_link).unwrap_err();
    let paths = Paths::new(&rig.state_dir);
    std::fs::write(&paths.snapshot, rig.plain_snapshot()).unwrap();
    let before = tree(&rig.state_dir);
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(!err.contains("If the join placed it"), "{err}");
    assert!(
        err.contains("stopped before placing a member list"),
        "{err}"
    );
    assert!(
        !named(&err).contains(&format!("{:?}", paths.snapshot)),
        "{err}"
    );
    assert_eq!(tree(&rig.state_dir), before);
}

/// When the removal after a failed step fails too, the error says which file
/// was left and to delete it by hand, with the step's own cause underneath:
/// a failed write, then a failed link, of the first record's temp (finding F1
/// of the local read). A temp already gone when the removal runs was not
/// left, so the error is the step's own, with no such clause (the scoped
/// review's finding 3). Unix only: a directory its owner cannot write is how
/// the removal is made to fail, and root ignores the mode, so it skips. The
/// directory's mode is restored on every exit, a panic included.
#[cfg(unix)]
#[test]
fn a_failed_removal_after_a_failed_step_is_named_never_dropped() {
    use std::os::unix::fs::PermissionsExt;
    struct Writable<'a>(&'a Path);
    impl Drop for Writable<'_> {
        fn drop(&mut self) {
            let _ = std::fs::set_permissions(self.0, std::fs::Permissions::from_mode(0o700));
        }
    }
    if rustix::process::geteuid().is_root() {
        eprintln!("SKIP: root ignores the directory's mode");
        return;
    }
    for (row, cause) in [
        ("a failed write", "no space left on the test's disk"),
        ("a failed link", "a link the test refuses"),
        ("a temp already gone", "no space left on the test's disk"),
    ] {
        let rig = Rig::new();
        let paths = Paths::new(&rig.state_dir);
        check_destinations(&paths, &rig.root_pub()).unwrap();
        let dir = paths.record_temp.parent().unwrap().to_path_buf();
        let _writable = Writable(&dir);
        let read_only = || std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500));
        let mut write = |file: &mut std::fs::File, bytes: &[u8]| {
            match row {
                "a failed write" => {
                    std::io::Write::write_all(file, &bytes[..bytes.len() / 2])?;
                    read_only()?;
                    return Err(std::io::Error::other(cause));
                }
                "a temp already gone" => {
                    std::fs::remove_file(&paths.record_temp)?;
                    return Err(std::io::Error::other(cause));
                }
                _ => {}
            }
            write_and_sync(file, bytes)
        };
        let mut link = |from: &Path, to: &Path| {
            if row == "a failed link" {
                read_only()?;
                return Err(std::io::Error::other(cause));
            }
            real_link(from, to)
        };
        let err = install(
            &paths,
            &rig.root_pub(),
            &rig.plain_snapshot(),
            &rig.me.endpoint_id,
            &mut Seams {
                link: &mut link,
                write: &mut write,
                after: &mut |_| Ok(()),
            },
        )
        .unwrap_err();
        let text = format!("{err:#}");
        assert!(!paths.record.exists(), "{row}: {text}");
        if row == "a temp already gone" {
            assert!(text.contains(cause), "{row}: {text}");
            assert!(!text.contains("was left"), "{row}: {text}");
            assert!(!paths.record_temp.exists(), "{row}: {text}");
            continue;
        }
        let left = format!(
            "{} was left, since removing it failed (",
            paths.record_temp.display()
        );
        let at_left = text.find(&left).unwrap_or_else(|| panic!("{row}: {text}"));
        let at_hand = text
            .find("); delete it by hand: ")
            .unwrap_or_else(|| panic!("{row}: {text}"));
        let at_cause = text.find(cause).unwrap_or_else(|| panic!("{row}: {text}"));
        assert!(at_left < at_hand && at_hand < at_cause, "{row}: {text}");
        assert!(
            paths.record_temp.exists(),
            "{row}: the error says the temp was left, but it is gone"
        );
    }
}

/// A write that fails part-way (a full disk) leaves no file at the name it
/// was creating. At the first record nothing at all is left, so a new join's
/// checks pass; at the root's temp the join's record is left alone, and leave
/// removes it. Either way the person runs no by-hand step.
#[test]
fn a_failed_write_leaves_no_file_behind() {
    for (fail_at, name) in [(0, "the first record"), (1, "the root's temp")] {
        let rig = Rig::new();
        let paths = Paths::new(&rig.state_dir);
        check_destinations(&paths, &rig.root_pub()).unwrap();
        let mut writes = 0;
        let mut write = |file: &mut std::fs::File, bytes: &[u8]| {
            writes += 1;
            if writes - 1 == fail_at {
                std::io::Write::write_all(file, &bytes[..bytes.len() / 2])?;
                return Err(std::io::Error::other("no space left on the test's disk"));
            }
            write_and_sync(file, bytes)
        };
        let err = install(
            &paths,
            &rig.root_pub(),
            &rig.plain_snapshot(),
            &rig.me.endpoint_id,
            &mut Seams {
                link: &mut real_link,
                write: &mut write,
                after: &mut |_| Ok(()),
            },
        )
        .unwrap_err();
        assert!(
            format!("{err:#}").contains("no space left on the test's disk"),
            "{name}: {err:#}"
        );
        assert!(
            !paths.record_temp.exists(),
            "{name}: the record's temp was left"
        );
        assert!(
            !paths.root_temp.exists(),
            "{name}: the root's temp was left"
        );
        assert!(!paths.root.exists() && !paths.snapshot.exists(), "{name}");
        if fail_at == 0 {
            assert!(!paths.record.exists(), "{name}");
            check_destinations(&paths, &rig.root_pub()).expect("a new join's checks pass");
        } else {
            leave(
                &paths,
                proxenos_mesh_cert::VerifierPolicy::AllowDevSoftware,
                crate::join::now_unix(),
            )
            .expect("leave removes the join's record");
            assert!(!paths.record.exists(), "{name}: the record stayed");
        }
    }
}
