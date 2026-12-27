// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property tests for `resolve_shared_path` over small random folders: what it
//! returns is the path that the kernel opens and holds no link, and it refuses
//! exactly the paths on which a link stands. The table twin is
//! `shared_path_table.rs`.
//!
//! The case count is set in code (`PROPTEST_CASES` still takes precedence).

#![cfg(unix)]

use proptest::prelude::*;
use proxenos_ipc::{SharedPathError, resolve_shared_path};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

const CASES: u32 = 256;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

/// A path of one to four parts from few names, so that they meet often.
fn parts() -> impl Strategy<Value = Vec<&'static str>> {
    proptest::collection::vec(prop_oneof![Just("a"), Just("b"), Just("c")], 1..=4)
}

/// The same with `.` and `..` among them.
fn asked() -> impl Strategy<Value = Vec<&'static str>> {
    proptest::collection::vec(
        prop_oneof![4 => Just("a"), 4 => Just("b"), 4 => Just("c"), 1 => Just("."), 2 => Just("..")],
        1..=6,
    )
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn a_path_is_refused_exactly_when_a_link_stands_on_it(
        folders in proptest::collection::vec(parts(), 0..5),
        files in proptest::collection::vec(parts(), 0..3),
        links in proptest::collection::vec((parts(), parts()), 0..4),
        asked in asked(),
    ) {
        let tmp = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(tmp.path()).unwrap();
        for folder in &folders {
            // One that a link or nothing stands in the way of is left out.
            let _ = fs::create_dir_all(base.join(folder.iter().collect::<PathBuf>()));
        }
        for file in &files {
            let file = base.join(file.iter().collect::<PathBuf>());
            if !file.exists() {
                let _ = fs::write(file, "");
            }
        }
        for (at, to) in &links {
            let _ = symlink(
                base.join(to.iter().collect::<PathBuf>()),
                base.join(at.iter().collect::<PathBuf>()),
            );
        }

        // The same walk by hand, one kernel question for each part, up to the
        // first link or missing part. A `..` that would leave the scratch folder
        // is not asked, nor a `.` behind a file.
        let (mut at, mut link, mut missing) = (base.clone(), None, false);
        let mut up_from_no_folder = false;
        let mut path = base.clone();
        for part in &asked {
            if link.is_some() || missing {
                up_from_no_folder |= missing && *part == "..";
                path.push(part);
                continue;
            }
            if (*part == ".." && at == base) || (*part == "." && at.is_file()) {
                continue;
            }
            path.push(part);
            match *part {
                "." => {}
                ".." if at.is_file() => {
                    missing = true;
                    up_from_no_folder = true;
                }
                ".." => {
                    at.pop();
                }
                name => {
                    at.push(name);
                    match fs::symlink_metadata(&at) {
                        Ok(m) if m.file_type().is_symlink() => link = Some(at.clone()),
                        Ok(_) => {}
                        Err(_) => missing = true,
                    }
                }
            }
        }

        match resolve_shared_path(&path) {
            Ok(resolved) => {
                prop_assert_eq!(link, None);
                prop_assert!(!up_from_no_folder);
                if missing {
                    prop_assert!(resolved.starts_with(&at));
                } else {
                    prop_assert_eq!(&resolved, &at);
                    prop_assert_eq!(&resolved, &fs::canonicalize(&path).unwrap());
                }
            }
            Err(SharedPathError::Link { link: found, .. }) => prop_assert_eq!(Some(found), link),
            // A `..` behind a missing part or a file names nothing.
            Err(e @ SharedPathError::Unreadable { .. }) => {
                prop_assert!(up_from_no_folder, "{}", e);
            }
        }
    }
}
