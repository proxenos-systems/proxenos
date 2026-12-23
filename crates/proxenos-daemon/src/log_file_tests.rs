// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The daemon's log file. The real daemon's half is `log_file_e2e`.

use std::fs;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use proptest::prelude::*;
use tempfile::TempDir;
use tracing::Dispatch;
use tracing::dispatcher::with_default;

use super::{Files, LogFile, cut, log_panics};

/// Small, so a few lines fill it.
const SMALL: usize = 64;

struct Rig {
    _dir: TempDir,
    path: PathBuf,
    log: LogFile,
}

fn rig() -> Rig {
    let dir = TempDir::new().unwrap();
    // In a folder the writer makes itself.
    let path = dir.path().join("logs").join("proxd.log");
    let log = LogFile::open(&path, SMALL).unwrap();
    Rig {
        _dir: dir,
        path,
        log,
    }
}

impl Rig {
    fn line(&self, text: &str) {
        (&self.log).write_all(text.as_bytes()).unwrap();
    }

    fn older(&self) -> PathBuf {
        self.path.with_file_name("proxd.log.1")
    }

    fn newest(&self) -> String {
        fs::read_to_string(&self.path).unwrap_or_default()
    }
}

/// Write lines of these lengths and hold the writer to its word after each.
fn check_lines(lengths: &[usize]) {
    let rig = rig();
    let mut all = String::new();
    for (i, &len) in lengths.iter().enumerate() {
        // Each line its own letter, its length counting the newline.
        let letter = char::from(b'a' + (i % 26) as u8);
        let mut line = letter.to_string().repeat(len.saturating_sub(1));
        line.push('\n');
        rig.line(&line);
        // A line longer than a whole file is cut to one.
        let kept = if line.len() > SMALL {
            format!("{}\n", &line[..SMALL - 1])
        } else {
            line
        };
        all.push_str(&kept);

        let names = fs::read_dir(rig.path.parent().unwrap()).unwrap().count();
        assert!(names <= 2, "{lengths:?}: {names} files after line {i}");
        let newest = rig.newest();
        let older = fs::read_to_string(rig.older()).unwrap_or_default();
        for text in [&newest, &older] {
            assert!(
                text.len() <= SMALL,
                "{lengths:?}: {} bytes after line {i}",
                text.len()
            );
        }
        assert!(newest.ends_with(&kept), "{lengths:?}: line {i} is not last");
        assert!(
            all.ends_with(&format!("{older}{newest}")),
            "{lengths:?}: a line is missing between the two files after line {i}"
        );
        assert!(
            older.len() + newest.len() == all.len() || newest.len() + older.len() > SMALL,
            "{lengths:?}: lines were dropped before the limit asked for it"
        );
    }
}

#[test]
fn two_files_within_the_limit_table() {
    for lengths in [
        &[1][..],
        // To the byte, then one over.
        &[SMALL, 1],
        &[SMALL - 1, 1, 1],
        &[SMALL / 2, SMALL / 2, 1],
        // Longer than a whole file: alone, and between others.
        &[SMALL + 1],
        &[10, 3 * SMALL, 10],
        // Several rotations: the older file is replaced.
        &[40; 7],
    ] {
        check_lines(lengths);
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    #[test]
    fn two_files_within_the_limit(lengths in prop::collection::vec(1..3 * SMALL, 1..24)) {
        check_lines(&lengths);
    }
}

#[test]
fn a_cut_never_splits_a_character() {
    for (text, max, want) in [
        ("abc", 3, "abc"),
        ("abc", 2, "ab"),
        ("aé", 3, "aé"),
        ("aé", 2, "a"),
        ("é", 1, ""),
        ("a🦀b", 4, "a"),
        ("a🦀b", 5, "a🦀"),
    ] {
        assert_eq!(
            cut(text.as_bytes(), max),
            want.as_bytes(),
            "{text} at {max}"
        );
    }
}

/// At a start the log goes on in the file that is there.
#[test]
fn a_new_start_goes_on_in_the_same_file() {
    let rig = rig();
    rig.line("before\n");
    let again = LogFile::open(&rig.path, SMALL).unwrap();
    (&again).write_all(b"after\n").unwrap();
    assert_eq!(rig.newest(), "before\nafter\n");
}

/// Someone takes the file or its folder away while proxd runs: the next line
/// is in a file at the path.
#[test]
fn a_file_taken_away_is_made_again() {
    let deleted = rig();
    deleted.line("one\n");
    fs::remove_file(&deleted.path).unwrap();
    deleted.line("two\n");
    assert_eq!(deleted.newest(), "two\n", "deleted");

    let moved = rig();
    moved.line("one\n");
    let elsewhere = moved.path.with_file_name("kept.log");
    fs::rename(&moved.path, &elsewhere).unwrap();
    moved.line("two\n");
    assert_eq!(moved.newest(), "two\n", "moved away");
    assert_eq!(fs::read_to_string(&elsewhere).unwrap(), "one\n");
}

/// Another file put at the path is the one that is written, and a whole
/// folder taken away is made again. Unix: Windows names no file identity here
/// and may keep a folder whose file is open.
#[cfg(unix)]
#[test]
fn a_replaced_file_or_a_deleted_folder_is_noticed() {
    let replaced = rig();
    replaced.line("one\n");
    let other = replaced.path.with_file_name("other");
    fs::write(&other, "other\n").unwrap();
    fs::rename(&other, &replaced.path).unwrap();
    replaced.line("two\n");
    assert_eq!(replaced.newest(), "other\ntwo\n");

    let deleted = rig();
    deleted.line("one\n");
    fs::remove_dir_all(deleted.path.parent().unwrap()).unwrap();
    deleted.line("two\n");
    assert_eq!(deleted.newest(), "two\n");
}

/// Moved away and another put in its place: on Windows the writer can't tell,
/// and goes on in the moved one, which must not grow past the limit either.
#[test]
fn a_moved_and_replaced_file_stays_within_the_limit() {
    let rig = rig();
    rig.line("one\n");
    let elsewhere = rig.path.with_file_name("kept.log");
    fs::rename(&rig.path, &elsewhere).unwrap();
    fs::write(&rig.path, "other\n").unwrap();
    let line = format!("{}\n", "x".repeat(39));
    for _ in 0..3 {
        rig.line(&line);
    }
    assert!(fs::metadata(&elsewhere).unwrap().len() <= SMALL as u64);
    assert_eq!(rig.newest(), line);
}

/// A file someone else let grow past the limit is moved aside, not lost.
#[test]
fn a_file_over_the_limit_before_proxd_is_moved_whole() {
    let rig = rig();
    let long = "x".repeat(3 * SMALL);
    fs::write(&rig.path, &long).unwrap();
    rig.line("one\n");
    assert_eq!(rig.newest(), "one\n");
    assert_eq!(fs::read_to_string(rig.older()).unwrap(), long);
}

/// A forked child's line goes past the lock and the file, to stderr (which
/// this test does not read).
#[test]
fn a_line_from_another_process_stays_out_of_the_file() {
    let mut rig = rig();
    rig.log.process = rig.log.process.wrapping_add(1);
    rig.line("from the child\n");
    assert_eq!(rig.newest(), "");
}

/// A rename that fails must not let the file grow: it is emptied.
#[test]
fn a_failed_rename_loses_old_lines_and_keeps_the_limit() {
    let rig = rig();
    // A folder that is not empty: nothing can be renamed over it.
    fs::create_dir(rig.older()).unwrap();
    fs::write(rig.older().join("in the way"), "").unwrap();
    let line = format!("{}\n", "x".repeat(39));
    for _ in 0..5 {
        rig.line(&line);
        assert_eq!(rig.newest(), line);
    }
}

/// Both names lead to one file: POSIX then renames nothing and reports
/// success, and the file must not grow on that word.
#[test]
fn a_rename_that_does_nothing_keeps_the_limit() {
    let rig = rig();
    fs::hard_link(&rig.path, rig.older()).unwrap();
    let line = format!("{}\n", "x".repeat(39));
    for _ in 0..5 {
        rig.line(&line);
        assert_eq!(rig.newest(), line);
    }
}

/// A pipe nobody reads, at the log's path or the last error's: neither open
/// may wait for a reader.
#[cfg(unix)]
#[test]
fn a_pipe_at_the_path_is_refused_without_waiting() {
    let dir = TempDir::new().unwrap();
    let pipe = dir.path().join("pipe");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success(), "INSTRUMENT: mkfifo");
    let (done, finished) = mpsc::channel();
    std::thread::spawn(move || {
        super::write_last_error(&pipe, "an error");
        done.send(LogFile::open(&pipe, SMALL).is_err()).unwrap();
    });
    let refused = finished.recv_timeout(Duration::from_secs(10));
    assert_eq!(refused, Ok(true));
}

/// Neither moved nor emptied: lines are dropped, nothing grows, and the log
/// goes on once it can.
#[cfg(unix)]
#[test]
fn a_file_that_can_be_neither_moved_nor_emptied_stops_growing() {
    use std::os::unix::fs::PermissionsExt as _;
    if rustix::process::geteuid().is_root() {
        eprintln!("SKIP: root ignores file modes; this pin needs a non-root runner");
        return;
    }
    let mode = |path: &std::path::Path, mode| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    let rig = rig();
    let folder = rig.path.parent().unwrap();
    let line = |c: &str| format!("{}\n", c.repeat(39));
    rig.line(&line("a"));
    mode(&rig.path, 0o400);
    mode(folder, 0o500);
    rig.line(&line("b"));
    rig.line(&line("c"));
    let stuck = rig.newest();
    mode(folder, 0o700);
    mode(&rig.path, 0o600);
    assert_eq!(stuck, line("a"));
    rig.line(&line("d"));
    assert_eq!(rig.newest(), line("d"));
}

/// The log names machines and addresses: no other account reads it.
#[cfg(unix)]
#[test]
fn the_files_are_this_accounts_alone() {
    use std::os::unix::fs::PermissionsExt as _;
    let rig = rig();
    rig.line(&"x".repeat(SMALL));
    rig.line("y\n");
    let last_error = rig.path.with_file_name("proxd.last-error.log");
    super::write_last_error(&last_error, "an error");
    let mode = |path: &std::path::Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(rig.path.parent().unwrap()), 0o700, "the folder");
    for file in [&rig.path, &rig.older(), &last_error] {
        assert_eq!(mode(file), 0o600, "{}", file.display());
    }
}

#[test]
fn the_last_error_is_one_error_of_bounded_size() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("proxd.last-error.log");
    super::write_last_error(&path, &"é".repeat(super::LAST_ERROR_LIMIT));
    let long = fs::read_to_string(&path).expect("whole characters");
    assert!(long.len() <= super::LAST_ERROR_LIMIT);
    super::write_last_error(&path, "short");
    let short = fs::read_to_string(&path).unwrap();
    assert!(short.ends_with(" stopped:\nshort\n"), "{short}");
    assert!(!short.contains('é'), "the last one is still there");
}

// The next two set the process's panic hook. It chains to the one before, and
// they look for their own words in their own files, so a sibling in the same
// process does not disturb them.

/// A daemon's subscriber on `log`, for one thread at a time.
fn dispatch_to(log: &Arc<LogFile>) -> Dispatch {
    Dispatch::new(
        tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(Arc::clone(log))
            .finish(),
    )
}

fn boom(text: &str) {
    panic!("{text}");
}

/// A panic inside the writer runs the hook while this thread holds the
/// writer's lock: the hook must not log it (it would wait for itself), and
/// the lock it poisons must not stop the log.
#[test]
fn a_panic_inside_the_writer_does_not_hang_or_end_the_log() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("proxd.log");
    let log = Arc::new(LogFile::open(&path, super::LIMIT).unwrap());
    log_panics(dir.path().join("proxd.last-error.log"));
    let (done, finished) = mpsc::channel();
    let dispatch = dispatch_to(&log);
    std::thread::spawn(move || {
        with_default(&dispatch, || {
            let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                log.with_files(|_: &mut Files| boom("inside the writer"));
            }))
            .is_err();
            tracing::info!("the next line");
            done.send(panicked).unwrap();
        });
    });
    let panicked = finished
        .recv_timeout(Duration::from_secs(10))
        .expect("the hook waits for its own thread, or the next line panicked");
    assert!(panicked, "INSTRUMENT: the panic inside the writer");
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("the next line"), "{text}");
    assert!(!text.contains("inside the writer"), "{text}");
}

/// A panic on the main thread ends the daemon, one in a task does not: both
/// are in the log, and only the first is the last error.
#[test]
fn only_a_panic_on_the_main_thread_is_the_last_error() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("proxd.log");
    let last_error = dir.path().join("proxd.last-error.log");
    let log = Arc::new(LogFile::open(&path, super::LIMIT).unwrap());
    let dispatch = dispatch_to(&log);
    // This thread stands for the daemon's main one.
    log_panics(last_error.clone());
    with_default(&dispatch, || {
        std::panic::catch_unwind(|| boom("on the main thread")).unwrap_err();
    });
    std::thread::spawn(move || with_default(&dispatch, || boom("in a task")))
        .join()
        .unwrap_err();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("on the main thread"), "{text}");
    assert!(text.contains("in a task"), "{text}");
    let kept = fs::read_to_string(&last_error).unwrap();
    assert!(kept.contains("on the main thread"), "{kept}");
    assert!(!kept.contains("in a task"), "{kept}");
}
