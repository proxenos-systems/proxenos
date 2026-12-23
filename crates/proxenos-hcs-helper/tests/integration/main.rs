// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The built helper exe, run as a user would start it. Windows only; empty
//! elsewhere.
//!
//! Owed release-readiness/t9/156: the helper is linked to `computecore.dll`, and
//! no file beside the exe makes Windows load another one. Each test plants a file
//! that is no DLL at all under a DLL's name, so an exe that takes it cannot start,
//! or cannot use it.
//!
//! That the planted file is taken when `build.rs` does not prevent it is each
//! test's control, and it is not in the test: it is the splice that takes the
//! setting out.

#![cfg(windows)]

use std::ffi::OsString;
use std::fs::File;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

const DLL: &str = "computecore.dll";
const NOT_A_DLL: &[u8] = b"not a DLL";

/// Copy the built helper into a new folder, let `prepare` put files beside it and
/// say how it is run, and run it there. Returns how it ended (`None`: not within
/// 30 s) and what it wrote to stderr.
fn run_beside(
    case: &str,
    prepare: impl FnOnce(&Path, &mut Command),
) -> (std::io::Result<Option<ExitStatus>>, String) {
    let folder =
        std::env::temp_dir().join(format!("proxenos-t9-156-{case}-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let exe = folder.join("proxenos-hcs-helper.exe");
    std::fs::copy(env!("CARGO_BIN_EXE_proxenos-hcs-helper"), &exe).unwrap();
    let stderr = folder.join("stderr.txt");
    let mut helper = Command::new(&exe);
    helper
        .stdout(Stdio::null())
        .stderr(File::create(&stderr).unwrap());
    prepare(&folder, &mut helper);

    let started = helper.spawn();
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
    let stderr = String::from_utf8_lossy(&std::fs::read(&stderr).unwrap()).into_owned();
    std::fs::remove_dir_all(&folder).unwrap();
    (ended, stderr)
}

/// The helper starts beside the files that `plant` puts there.
#[track_caller]
fn starts_beside(case: &str, plant: impl FnOnce(&Path)) {
    let (ended, _) = run_beside(case, |folder, helper| {
        plant(folder);
        helper.arg("--help");
    });
    assert!(
        matches!(&ended, Ok(Some(status)) if status.success()),
        "the helper did not start: {ended:?}"
    );
}

/// Planted under the name of every DLL in the system folder, so the DLLs that
/// Windows' own DLLs load in turn are covered too, as far as `--help` loads them:
/// no command runs here.
#[test]
fn a_dll_planted_beside_the_helper_is_not_loaded() {
    let names: Vec<OsString> = std::fs::read_dir(proxenos_hcs::system_dir().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .filter(|name| {
            Path::new(name)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("dll"))
        })
        .collect();
    assert!(names.len() > 1000, "INSTRUMENT: {} DLLs", names.len());
    assert!(
        names.iter().any(|name| name.eq_ignore_ascii_case(DLL)),
        "INSTRUMENT: no {DLL}"
    );
    starts_beside("dll", |folder| {
        for name in &names {
            std::fs::write(folder.join(name), NOT_A_DLL).unwrap();
        }
    });
}

/// A DLL that is loaded by its name while the helper runs: Rust loads
/// `dbghelp.dll` that way to put names in a backtrace. The planted one is no DLL,
/// so with it no function has a name. The command fails before it starts
/// `schtasks.exe`.
#[test]
fn a_dll_loaded_by_name_comes_from_the_system_folder() {
    let (ended, stderr) = run_beside("by-name", |folder, helper| {
        std::fs::write(folder.join("dbghelp.dll"), NOT_A_DLL).unwrap();
        helper
            .args(["install-daemon-task", "--proxd"])
            .arg(folder.join("absent.exe"))
            .env("RUST_BACKTRACE", "1")
            .env_remove("RUST_LIB_BACKTRACE");
    });
    assert!(
        matches!(&ended, Ok(Some(status)) if !status.success())
            && stderr.contains("proxd not found at"),
        "INSTRUMENT: {ended:?}: {stderr}"
    );
    // Windows' own function that every thread starts in.
    assert!(stderr.contains("BaseThreadInitThunk"), "{stderr}");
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
