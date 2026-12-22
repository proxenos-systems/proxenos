// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The built helper exe, run as a user would start it. Windows only; empty
//! elsewhere.
//!
//! Owed release-readiness/t9/156: the helper is linked to `computecore.dll`, and
//! no file beside the exe makes Windows load another one. Each test plants a file
//! of that name that is no DLL at all, so an exe that takes it cannot start.
//!
//! That the planted file is taken when `build.rs` does not prevent it is each
//! test's control, and it is not in the test: it is the splice that takes the
//! setting out.

#![cfg(windows)]

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const DLL: &str = "computecore.dll";
const NOT_A_DLL: &[u8] = b"not a DLL";

/// Copy the built helper into a new folder, let `plant` put files beside it, and
/// start it there.
#[track_caller]
fn starts_beside(case: &str, plant: impl FnOnce(&Path)) {
    let folder =
        std::env::temp_dir().join(format!("proxenos-t9-156-{case}-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let exe = folder.join("proxenos-hcs-helper.exe");
    std::fs::copy(env!("CARGO_BIN_EXE_proxenos-hcs-helper"), &exe).unwrap();
    plant(&folder);

    let started = Command::new(&exe)
        .arg("--help")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    // A deadline: when a DLL cannot be loaded, Windows may show an error box and
    // wait for someone to close it.
    let deadline = Instant::now() + Duration::from_secs(30);
    let ended = started.map(|mut helper| {
        loop {
            if let Some(status) = helper.try_wait().unwrap() {
                break Some(status);
            }
            if Instant::now() > deadline {
                helper.kill().unwrap();
                helper.wait().unwrap();
                break None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    });
    std::fs::remove_dir_all(&folder).unwrap();
    assert!(
        matches!(&ended, Ok(Some(status)) if status.success()),
        "the helper did not start: {ended:?}"
    );
}

#[test]
fn a_dll_planted_beside_the_helper_is_not_loaded() {
    starts_beside("dll", |folder| {
        std::fs::write(folder.join(DLL), NOT_A_DLL).unwrap();
    });
}

/// An empty `<exe>.local` file sends every DLL name to the exe's folder first.
#[test]
fn a_local_file_beside_the_helper_redirects_no_dll() {
    starts_beside("local-file", |folder| {
        std::fs::write(folder.join(DLL), NOT_A_DLL).unwrap();
        std::fs::write(folder.join("proxenos-hcs-helper.exe.local"), b"").unwrap();
    });
}

/// A folder of that name does the same with the DLLs in it.
#[test]
fn a_local_folder_beside_the_helper_redirects_no_dll() {
    starts_beside("local-folder", |folder| {
        let local = folder.join("proxenos-hcs-helper.exe.local");
        std::fs::create_dir(&local).unwrap();
        std::fs::write(local.join(DLL), NOT_A_DLL).unwrap();
    });
}

/// A manifest beside the exe can name a DLL as the program's own file.
#[test]
fn a_manifest_beside_the_helper_redirects_no_dll() {
    starts_beside("manifest", |folder| {
        std::fs::write(folder.join(DLL), NOT_A_DLL).unwrap();
        std::fs::write(
            folder.join("proxenos-hcs-helper.exe.manifest"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="planted" version="1.0.0.0" processorArchitecture="amd64"/>
  <file name="{DLL}"/>
</assembly>
"#
            ),
        )
        .unwrap();
    });
}
