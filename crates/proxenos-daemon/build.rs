// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Build-time housekeeping for `proxd`.
//!
//! The macOS daemon binds a vsock listener on (CID=2, port=52000)
//! for AVF guest VMs (milestone 4.5b/c). That bind succeeds only on
//! a binary codesigned with `com.apple.security.virtualization`.
//! Cargo has no native post-build hook, so we cannot run `codesign`
//! against the final artifact from here — by the time `build.rs`
//! returns, the linker hasn't run yet. Instead we surface a
//! `cargo:warning` reminding the developer to run
//! `scripts/codesign-proxd-macos.sh` after the build. The script is
//! idempotent so re-runs are cheap.
//!
//! Skipped on non-macOS targets and on debug builds — dev iteration
//! over UDS doesn't need the entitlement (the vsock bind WARN is
//! benign on an unsigned daemon).
//!
//! On Windows it also sets where the DLLs come from that `proxd` is linked to.

#[path = "../proxenos-ipc/windows_link_args.rs"]
mod windows_link_args;

fn main() {
    windows_link_args::take_linked_dlls_from_system_dir_only();
    windows_link_args::load_advapi32_at_first_use();
    println!("cargo:rerun-if-changed=proxd.entitlements");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let profile = std::env::var("PROFILE").unwrap_or_default();
    if target_os == "macos" && profile == "release" {
        println!(
            "cargo:warning=After build: run scripts/codesign-proxd-macos.sh to apply the com.apple.security.virtualization entitlement (required for vsock bind on CID=2 port=52000)."
        );
    }
}
