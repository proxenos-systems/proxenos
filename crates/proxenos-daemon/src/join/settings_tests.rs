// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The join's settings file under the ownership contract: the record names it
//! before it is there, it is the last of the join's writes, and leave deletes it
//! first, and only when the record names it.

use super::super::rig::{Rig, tree};
use super::*;

const FIRST: &[u8] = b"the first join's settings";
const SECOND: &[u8] = b"the second join's settings";

const SETTINGS_POINTS: [Point; 4] = [
    Point::SettingsMarkTempWritten,
    Point::SettingsMarked,
    Point::SettingsTempWritten,
    Point::SettingsPlaced,
];

/// Run `f` with the real seams and a stop after `stop_at` (the error stands in
/// for the process dying there).
fn stopping<T>(stop_at: Option<Point>, f: impl FnOnce(&mut Seams<'_>) -> T) -> T {
    let mut link = |from: &Path, to: &Path| std::fs::hard_link(from, to);
    let mut after = |p: Point| {
        if Some(p) == stop_at {
            Err(std::io::Error::other("stopped here by the test"))
        } else {
            Ok(())
        }
    };
    f(&mut Seams {
        link: &mut link,
        write: &mut write_and_sync,
        after: &mut after,
    })
}

/// A machine whose trust files a join installed, with no settings file yet.
fn installed() -> (Rig, Paths) {
    let rig = Rig::new();
    let paths = Paths::new(&rig.state_dir);
    install_again(&rig, &paths).unwrap();
    (rig, paths)
}

fn install_again(rig: &Rig, paths: &Paths) -> Result<()> {
    check_destinations(paths, &rig.root_pub())?;
    stopping(None, |seams| {
        install(
            paths,
            &rig.root_pub(),
            &rig.plain_snapshot(),
            &rig.me.endpoint_id,
            seams,
        )
    })
}

fn write(paths: &Paths, contents: &[u8], stop_at: Option<Point>) -> Result<()> {
    stopping(stop_at, |seams| write_settings(paths, contents, seams))
}

fn leave_here(paths: &Paths) -> Result<Removed> {
    leave(
        paths,
        proxenos_mesh_cert::VerifierPolicy::AllowDevSoftware,
        crate::join::now_unix(),
    )
}

fn names(rig: &Rig) -> Vec<PathBuf> {
    tree(&rig.state_dir).into_iter().map(|(p, _)| p).collect()
}

/// Until its last step the write leaves no settings file, so the mesh is not
/// turned on; and leave cleans up after a stop at each point, the mark with no
/// file included.
#[test]
fn a_write_stopped_at_any_point_is_cleaned_by_leave() {
    for point in SETTINGS_POINTS {
        let clean = names(&Rig::new()).len();
        let (rig, paths) = installed();
        let err = write(&paths, FIRST, Some(point)).expect_err("a stop at each point");
        assert!(
            format!("{err:#}").contains("stopped here"),
            "{point:?}: {err:#}"
        );
        assert_eq!(
            paths.settings.exists(),
            point == Point::SettingsPlaced,
            "{point:?}: the file is the last write"
        );
        leave_here(&paths).unwrap_or_else(|e| panic!("{point:?}: leave failed: {e:#}"));
        assert_eq!(names(&rig).len(), clean, "{point:?}: {:?}", names(&rig));
        install_again(&rig, &paths)
            .unwrap_or_else(|e| panic!("{point:?}: a join after leave failed: {e:#}"));
    }
}

/// A later write replaces the whole file or leaves the earlier one as it was,
/// also after a write that stopped part-way.
#[test]
fn a_later_write_replaces_the_file_whole_or_leaves_it() {
    let (_rig, paths) = installed();
    write(&paths, FIRST, None).unwrap();
    let record = std::fs::read(&paths.record).unwrap();
    write(&paths, SECOND, Some(Point::SettingsTempWritten)).unwrap_err();
    assert_eq!(std::fs::read(&paths.settings).unwrap(), FIRST);
    write(&paths, SECOND, None).expect("a write after one that stopped");
    assert_eq!(std::fs::read(&paths.settings).unwrap(), SECOND);
    assert!(!paths.settings_temp.exists());
    assert_eq!(std::fs::read(&paths.record).unwrap(), record);
    let named = parse_record(&record).unwrap();
    assert_eq!((named.version, named.files.len()), (2, 3));
}

/// A machine whose trust files are not all in place gets no settings file: it
/// would turn the mesh on without them.
#[test]
fn a_join_that_did_not_finish_gets_no_settings_file() {
    let rig = Rig::new();
    let paths = Paths::new(&rig.state_dir);
    write(&paths, FIRST, None).expect_err("no record at all");
    stopping(Some(Point::RootMarked), |seams| {
        install(
            &paths,
            &rig.root_pub(),
            &rig.plain_snapshot(),
            &rig.me.endpoint_id,
            seams,
        )
    })
    .unwrap_err();
    let before = tree(&rig.state_dir);
    write(&paths, FIRST, None).expect_err("the member list is not installed");
    assert_eq!(tree(&rig.state_dir), before);
}

/// The settings file goes first, so a leave that is cut off leaves the mesh off
/// where no `[mesh]` table is typed; the record goes last, so it can run again.
#[test]
fn leave_deletes_the_settings_file_first_and_the_record_last() {
    let (rig, paths) = installed();
    write(&paths, FIRST, None).unwrap();
    let clean = names(&Rig::new()).len();
    let order = leave_here(&paths).unwrap().files;
    assert_eq!(order.first(), Some(&paths.settings), "{order:?}");
    assert_eq!(order.last(), Some(&paths.record), "{order:?}");
    assert_eq!(names(&rig).len(), clean);

    let first = rig.state_dir.clone();
    for cut in 1..order.len() {
        let (rig, paths) = installed();
        write(&paths, FIRST, None).unwrap();
        for gone in &order[..cut] {
            let name = gone.strip_prefix(&first).unwrap();
            std::fs::remove_file(rig.state_dir.join(name)).unwrap();
        }
        leave_here(&paths).unwrap_or_else(|e| panic!("a second leave after {cut}: {e:#}"));
        assert_eq!(names(&rig).len(), clean, "after {cut}: {:?}", names(&rig));
    }
}

/// A file at the settings file's name, or at its temporary name, that no record
/// names is somebody else's: a join, the write and leave refuse, name it, and
/// change nothing.
#[test]
fn a_settings_file_that_no_record_names_is_never_adopted_or_deleted() {
    for temp in [false, true] {
        let at = |paths: &Paths| {
            if temp {
                paths.settings_temp.clone()
            } else {
                paths.settings.clone()
            }
        };
        let (rig, paths) = installed();
        std::fs::write(at(&paths), b"typed by a person").unwrap();
        let before = tree(&rig.state_dir);
        let shown = at(&paths).display().to_string();
        let write = format!("{:#}", write(&paths, FIRST, None).unwrap_err());
        assert!(write.contains(&shown), "{write}");
        assert_eq!(tree(&rig.state_dir), before, "the write changed something");
        let left = format!("{:#}", leave_here(&paths).unwrap_err());
        assert!(
            left.contains(&shown) && left.contains("removes nothing"),
            "{left}"
        );
        assert_eq!(tree(&rig.state_dir), before, "leave changed something");

        let rig = Rig::new();
        let paths = Paths::new(&rig.state_dir);
        std::fs::write(at(&paths), b"typed by a person").unwrap();
        let before = tree(&rig.state_dir);
        let joined = format!("{:#}", install_again(&rig, &paths).unwrap_err());
        assert!(
            joined.contains(&at(&paths).display().to_string()),
            "{joined}"
        );
        assert_eq!(tree(&rig.state_dir), before, "the join changed something");
    }
}

/// The refused start sends the person to leave, so leave removes a file that the
/// record names whatever it holds by now. A link or a folder there refuses.
#[test]
fn leave_removes_a_named_settings_file_that_cannot_be_used() {
    let (_rig, paths) = installed();
    write(&paths, FIRST, None).unwrap();
    std::fs::write(&paths.settings, b"\xff\xfe cut off").unwrap();
    leave_here(&paths).expect("leave with a damaged settings file");
    assert!(!paths.settings.exists() && !paths.record.exists());

    let (rig, paths) = installed();
    write(&paths, FIRST, None).unwrap();
    std::fs::remove_file(&paths.settings).unwrap();
    std::fs::create_dir(&paths.settings).unwrap();
    let before = tree(&rig.state_dir);
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(err.contains("is not a regular file"), "{err}");
    assert_eq!(tree(&rig.state_dir), before);
}

/// Where leave refuses for another file, the by-hand text names the settings file
/// with the others: left behind without the root key, it stops the daemon's start.
#[test]
fn the_by_hand_text_names_the_settings_file() {
    let (_rig, paths) = installed();
    write(&paths, FIRST, None).unwrap();
    std::fs::write(&paths.root, b"another root").unwrap();
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(err.contains(&format!("{:?}", paths.settings)), "{err}");
    assert!(paths.settings.exists(), "a refused leave removes nothing");

    std::fs::remove_file(&paths.record).unwrap();
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(err.contains("join.toml"), "no record: {err}");
}

/// Of every version, state and set of marks, the reader takes the four that the
/// writer makes, in their order.
#[test]
fn only_the_four_records_that_the_writer_makes_are_read() {
    let rig = Rig::new();
    let all = [
        (rel(ROOT_FILE), rel(ROOT_TEMP)),
        (rel(SNAPSHOT_FILE), rel(SNAPSHOT_TEMP)),
        (JOIN_FILE.to_string(), SETTINGS_TEMP.to_string()),
    ];
    let mut read = Vec::new();
    for version in 0..=3 {
        for state in [State::Installing, State::Installed] {
            for count in 1..=3 {
                for marks in 0..1u8 << count {
                    let marked = |i: usize| marks & (1 << i) != 0;
                    let record = Record {
                        version,
                        files: all[..count]
                            .iter()
                            .enumerate()
                            .map(|(i, (path, temp))| RecordFile {
                                path: path.clone(),
                                temp: temp.clone(),
                                linked: marked(i),
                            })
                            .collect(),
                        ..Record::new(state, &rig.root_pub(), &rig.me.endpoint_id)
                    };
                    let json = serde_json::to_vec(&record).unwrap();
                    if let Ok(record) = parse_record(&json) {
                        let marks: Vec<bool> = record.files.iter().map(|f| f.linked).collect();
                        read.push((step(&record).unwrap(), version, state, marks));
                    }
                }
            }
        }
    }
    read.sort_by_key(|r| r.0);
    assert_eq!(
        read,
        [
            (0, 2, State::Installing, vec![false, false]),
            (1, 2, State::Installing, vec![true, false]),
            (2, 2, State::Installed, vec![true, true]),
            (3, 2, State::Installed, vec![true, true, true]),
        ]
    );
}

/// A record that an older proxd wrote (version 1) refuses a leave and a join on
/// its root, by its cause; nothing is installed or removed.
#[test]
fn a_record_that_an_older_proxd_wrote_refuses_a_leave_and_a_join() {
    let (rig, paths) = installed();
    let record = std::fs::read_to_string(&paths.record).unwrap();
    let older = record.replace("\"version\":2", "\"version\":1");
    assert!(older.contains("\"version\":1"), "{older}");
    std::fs::write(&paths.record, older).unwrap();
    let before = tree(&rig.state_dir);
    let left = leave_here(&paths).map(|_| "leave");
    let joined = own_install(&paths, &rig.root_pub(), &rig.me.endpoint_id).map(|_| "a join");
    for (result, says) in [
        (left, "`proxd leave` removes nothing"),
        (joined, NOTHING_INSTALLED_OR_REMOVED),
    ] {
        let err = format!(
            "{:#}",
            result.expect_err("an older proxd's record was taken")
        );
        assert!(err.contains(says), "{err}");
        assert!(err.contains("an older proxd wrote it"), "{err}");
        assert!(err.contains("To clean up by hand, see"), "{err}");
    }
    assert_eq!(tree(&rig.state_dir), before);
}

/// A record from before the settings file, beside the one that names it, is an
/// earlier step that no write leaves: refused, and nothing is removed.
#[test]
fn an_earlier_record_beside_the_one_that_names_the_file_is_refused() {
    let (rig, paths) = installed();
    let earlier = std::fs::read(&paths.record).unwrap();
    write(&paths, FIRST, None).unwrap();
    std::fs::write(&paths.record_temp, earlier).unwrap();
    let before = tree(&rig.state_dir);
    let err = format!("{:#}", leave_here(&paths).unwrap_err());
    assert!(
        err.contains("is not a join record this build wrote"),
        "{err}"
    );
    assert_eq!(tree(&rig.state_dir), before);
}

/// Owner-only from its creation, as the trust files are.
#[cfg(unix)]
#[test]
fn the_settings_file_is_owner_only() {
    use std::os::unix::fs::PermissionsExt as _;
    let (_rig, paths) = installed();
    write(&paths, FIRST, None).unwrap();
    let mode = std::fs::metadata(&paths.settings).unwrap().permissions();
    assert_eq!(mode.mode() & 0o777, 0o600);
}
