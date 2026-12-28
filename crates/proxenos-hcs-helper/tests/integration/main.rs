// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The built helper exe, run as a user would start it. Windows only; empty
//! elsewhere.
//!
//! Owed release-readiness/t9/156: the helper is linked to `computecore.dll`, and
//! no file beside the exe makes Windows load another one.

#![cfg(windows)]

#[path = "../../../proxenos-ipc/tests/shared/planted_dlls.rs"]
mod planted_dlls;
mod stop_by_id;

const PROGRAM: planted_dlls::Program = planted_dlls::Program {
    exe: env!("CARGO_BIN_EXE_proxenos-hcs-helper"),
    linked_to: "computecore.dll",
};

#[test]
fn a_dll_planted_beside_the_helper_is_not_loaded() {
    PROGRAM.starts_beside_planted_dlls();
}

#[test]
fn a_local_file_beside_the_helper_redirects_no_dll() {
    PROGRAM.starts_beside_a_local_file();
}

#[test]
fn a_local_folder_beside_the_helper_redirects_no_dll() {
    PROGRAM.starts_beside_a_local_folder();
}

#[test]
fn a_manifest_beside_the_helper_redirects_no_dll() {
    PROGRAM.starts_beside_a_manifest();
}

/// The command fails before it starts `schtasks.exe`.
#[test]
fn a_dll_loaded_by_name_comes_from_the_system_folder() {
    PROGRAM.loads_by_name_from_the_system_folder(
        |folder, helper| {
            helper
                .args(["install-daemon-task", "--proxd"])
                .arg(folder.join("absent.exe"));
        },
        "proxd not found at",
    );
}
