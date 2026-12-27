// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Where the built `proxenos-ssh` takes its DLLs from (owed
//! release-readiness/t9/168). The planted files are for Windows only.

#[cfg(windows)]
#[path = "../../proxenos-ipc/tests/shared/planted_dlls.rs"]
mod planted_dlls;

#[cfg(windows)]
const PROGRAM: planted_dlls::Program = planted_dlls::Program {
    exe: env!("CARGO_BIN_EXE_proxenos-ssh"),
    linked_to: "VCRUNTIME140.dll",
};

#[cfg(windows)]
#[test]
fn a_dll_planted_beside_proxenos_ssh_is_not_loaded() {
    PROGRAM.starts_beside_planted_dlls();
}

#[cfg(windows)]
#[test]
fn a_local_file_beside_proxenos_ssh_redirects_no_dll() {
    PROGRAM.starts_beside_a_local_file();
}

#[cfg(windows)]
#[test]
fn a_local_folder_beside_proxenos_ssh_redirects_no_dll() {
    PROGRAM.starts_beside_a_local_folder();
}

#[cfg(windows)]
#[test]
fn a_manifest_beside_proxenos_ssh_redirects_no_dll() {
    PROGRAM.starts_beside_a_manifest();
}

/// `proxenos-ssh` prints its errors on one line, never with a backtrace, so the
/// check that the other programs have for a DLL loaded by its name cannot see it.
/// This reads the source instead: the call is the first statement of `main`.
#[test]
fn main_limits_dll_loading_before_anything_else() {
    let mut main = include_str!("../src/main.rs")
        .lines()
        .skip_while(|line| *line != "fn main() {")
        .skip(1)
        .map(str::trim)
        .filter(|line| !line.starts_with("//"));
    assert_eq!(main.next(), Some("#[cfg(windows)]"));
    assert_eq!(
        main.next(),
        Some("if let Err(e) = proxenos_ipc::load_dlls_from_system_dir_only()")
    );
}
