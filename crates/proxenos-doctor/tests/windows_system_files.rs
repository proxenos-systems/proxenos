// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Where `proxenos-doctor virtualization` takes Windows' own files from, through
//! the real binary (owed release-readiness/t9/168). Windows only; empty elsewhere.
//! The rest of its report depends on the host, and so does its exit code.

#![cfg(windows)]

use std::fs::File;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Copy the doctor into a new folder, let `prepare` put files there and say how it
/// is run, and run its report there. Returns all that it wrote.
fn report(case: &str, prepare: impl FnOnce(&Path, &mut Command)) -> String {
    let folder =
        std::env::temp_dir().join(format!("proxenos-t9-168-{case}-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let exe = folder.join("proxenos-doctor.exe");
    std::fs::copy(env!("CARGO_BIN_EXE_proxenos-doctor"), &exe).unwrap();
    let mut doctor = Command::new(&exe);
    doctor.arg("virtualization");
    prepare(&folder, &mut doctor);

    let written = folder.join("report.txt");
    let output = File::create(&written).unwrap();
    let mut doctor = doctor
        .stdin(Stdio::null())
        .stdout(output.try_clone().unwrap())
        .stderr(output)
        .spawn()
        .unwrap();
    // A deadline: when a DLL cannot be loaded, Windows may show an error box and
    // wait for someone to close it. `systeminfo` alone can take many seconds.
    let deadline = Instant::now() + Duration::from_secs(120);
    let ended = loop {
        if let Some(status) = doctor.try_wait().unwrap() {
            break Some(status);
        }
        if Instant::now() > deadline {
            doctor.kill().unwrap();
            doctor.wait().unwrap();
            break None;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let text = String::from_utf8_lossy(&std::fs::read(&written).unwrap()).into_owned();
    // Before the asserts, and a failure is let go: after the deadline a program that
    // the doctor started can still hold the report open, and that must not hide what
    // the report says.
    let _ = std::fs::remove_dir_all(&folder);
    // The first line, a component's line and the last check's line.
    for part in ["capability probe", "computecore.dll", "  token"] {
        assert!(
            text.contains(part),
            "no report ({part:?} is missing), ended {ended:?}: {text}"
        );
    }
    text
}

/// The doctor says whether a machine has HCS, so it must start on one that has
/// not. A dependency on `proxenos-hcs` can link it to one of these DLLs: Windows
/// would then take the planted file, which is no DLL, and the doctor would not
/// start.
#[test]
fn the_doctor_is_not_linked_to_hcs() {
    report("hcs", |folder, _| {
        for name in ["computecore.dll", "virtdisk.dll"] {
            let planted = folder.join(name);
            std::fs::write(&planted, b"not a DLL").unwrap();
            assert!(planted.is_file(), "INSTRUMENT: {planted:?}");
        }
    });
}

/// The planted files are no programs, so a doctor that takes one cannot start it
/// and says that it "could not query".
#[test]
fn a_program_planted_beside_the_doctor_is_not_started() {
    let text = report("programs", |folder, _| {
        for name in ["sc.exe", "systeminfo.exe", "whoami.exe"] {
            let planted = folder.join(name);
            std::fs::write(&planted, b"not a program").unwrap();
            assert!(planted.is_file(), "INSTRUMENT: {planted:?}");
        }
    });
    assert!(!text.contains("could not query"), "{text}");
}

/// An account can set `SystemRoot` for itself. With it pointed at an empty folder,
/// a doctor that goes by it reports the files as absent from there.
#[test]
fn the_system_folder_is_not_taken_from_a_variable() {
    const ELSEWHERE: &str = "not-the-windows-folder";
    let text = report("variable", |folder, doctor| {
        let elsewhere = folder.join(ELSEWHERE);
        std::fs::create_dir(&elsewhere).unwrap();
        doctor.env("SystemRoot", elsewhere);
    });
    assert!(!text.contains(ELSEWHERE), "{text}");
}
