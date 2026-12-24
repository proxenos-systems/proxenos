// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Where the built test client takes its DLLs from (owed release-readiness/t9/168).
//! Windows only; empty elsewhere.

#![cfg(windows)]

#[path = "../../proxenos-ipc/tests/shared/planted_dlls.rs"]
mod planted_dlls;

const PROGRAM: planted_dlls::Program = planted_dlls::Program {
    exe: env!("CARGO_BIN_EXE_proxenos-test-client"),
    linked_to: "VCRUNTIME140.dll",
};

#[test]
fn a_dll_planted_beside_the_test_client_is_not_loaded() {
    PROGRAM.starts_beside_planted_dlls();
}

#[test]
fn a_local_file_beside_the_test_client_redirects_no_dll() {
    PROGRAM.starts_beside_a_local_file();
}

#[test]
fn a_local_folder_beside_the_test_client_redirects_no_dll() {
    PROGRAM.starts_beside_a_local_folder();
}

#[test]
fn a_manifest_beside_the_test_client_redirects_no_dll() {
    PROGRAM.starts_beside_a_manifest();
}

/// No daemon serves that pipe.
#[test]
fn a_dll_that_the_test_client_loads_by_name_comes_from_the_system_folder() {
    PROGRAM.loads_by_name_from_the_system_folder(
        |_, client| {
            client
                .arg("--pipe")
                .arg(format!(r"\\.\pipe\proxenos-absent-{}", std::process::id()))
                .arg("get-identity");
        },
        "connect to daemon pipe",
    );
}
