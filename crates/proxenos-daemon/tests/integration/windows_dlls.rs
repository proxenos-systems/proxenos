// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Where the built `proxd` takes its DLLs from (owed release-readiness/t9/168). No
//! daemon starts here; `host_door_pipe_e2e` shows that one still gets WMI's answer.

#![cfg(windows)]

#[path = "../../../proxenos-ipc/tests/shared/planted_dlls.rs"]
mod planted_dlls;

const PROGRAM: planted_dlls::Program = planted_dlls::Program {
    exe: env!("CARGO_BIN_EXE_proxd"),
    linked_to: "VCRUNTIME140.dll",
};

#[test]
fn a_dll_planted_beside_proxd_is_not_loaded() {
    PROGRAM.starts_beside_planted_dlls();
}

#[test]
fn a_local_file_beside_proxd_redirects_no_dll() {
    PROGRAM.starts_beside_a_local_file();
}

#[test]
fn a_local_folder_beside_proxd_redirects_no_dll() {
    PROGRAM.starts_beside_a_local_folder();
}

#[test]
fn a_manifest_beside_proxd_redirects_no_dll() {
    PROGRAM.starts_beside_a_manifest();
}

/// `proxd` refuses that agent socket before it opens a store or a pipe.
#[test]
fn a_dll_that_proxd_loads_by_name_comes_from_the_system_folder() {
    PROGRAM.loads_by_name_from_the_system_folder(
        |folder, proxd| {
            proxd
                .arg("--state-dir")
                .arg(folder.join("state"))
                .args(["--ssh-agent-socket", "no-pipe"]);
        },
        "ssh_agent_socket is not a named-pipe path",
    );
}
