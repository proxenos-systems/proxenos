// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Where `proxenos-doctor virtualization` takes Windows' own files from, through
//! the real binary (owed release-readiness/t9/168). Windows only; empty elsewhere.
//! The rest of its report depends on the host, and so does its exit code. Below it,
//! where the doctor takes its DLLs from.

#![cfg(windows)]

#[path = "../../proxenos-ipc/tests/shared/planted_dlls.rs"]
mod planted_dlls;

use object::Object as _;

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
/// not. A dependency on `proxenos-hcs` can link it to one of these DLLs. A planted
/// file would not show that: Windows takes no DLL from beside the doctor.
#[test]
fn the_doctor_is_not_linked_to_hcs() {
    let doctor = std::fs::read(env!("CARGO_BIN_EXE_proxenos-doctor")).unwrap();
    let doctor = object::read::pe::PeFile64::parse(&*doctor).unwrap();
    let linked: Vec<String> = doctor
        .import_libraries()
        .unwrap()
        .map(|library| String::from_utf8_lossy(library.unwrap().name()).to_ascii_lowercase())
        .collect();
    let linked_to = |name: &str| linked.iter().any(|library| library == name);
    assert!(linked_to("kernel32.dll"), "INSTRUMENT: {linked:?}");
    for hcs in ["computecore.dll", "virtdisk.dll"] {
        assert!(!linked_to(hcs), "{linked:?}");
    }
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

const PROGRAM: planted_dlls::Program = planted_dlls::Program {
    exe: env!("CARGO_BIN_EXE_proxenos-doctor"),
    linked_to: "VCRUNTIME140.dll",
};

#[test]
fn a_dll_planted_beside_the_doctor_is_not_loaded() {
    PROGRAM.starts_beside_planted_dlls();
}

#[test]
fn a_local_file_beside_the_doctor_redirects_no_dll() {
    PROGRAM.starts_beside_a_local_file();
}

#[test]
fn a_local_folder_beside_the_doctor_redirects_no_dll() {
    PROGRAM.starts_beside_a_local_folder();
}

#[test]
fn a_manifest_beside_the_doctor_redirects_no_dll() {
    PROGRAM.starts_beside_a_manifest();
}

/// The report goes to a file that is open for reading only, so its first line
/// panics, before the doctor starts any of Windows' programs.
#[test]
fn a_dll_that_the_doctor_loads_by_name_comes_from_the_system_folder() {
    PROGRAM.loads_by_name_from_the_system_folder(
        |folder, doctor| {
            let read_only = folder.join("read-only.txt");
            std::fs::write(&read_only, b"").unwrap();
            doctor
                .arg("virtualization")
                .stdout(File::open(&read_only).unwrap());
        },
        "failed printing to stdout",
    );
}
