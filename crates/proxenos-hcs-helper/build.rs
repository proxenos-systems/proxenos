// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! On Windows, sets where this program's linked DLLs come from.

#[path = "../proxenos-ipc/windows_link_args.rs"]
mod windows_link_args;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    windows_link_args::take_linked_dlls_from_system_dir_only();
}
