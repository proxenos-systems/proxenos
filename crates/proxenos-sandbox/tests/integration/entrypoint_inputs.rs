// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The build script watches everything the agent entrypoint is built from
//! (owed/release-readiness/t7/27). It prints each path of one list as a rerun
//! line and hands the same list to this test. Not held here: a new path
//! dependency of the entrypoint that nobody adds to that list. The second test
//! does the same for what the guests' build scripts share
//! (owed/release-readiness/t9/163).

use std::path::Path;

#[test]
fn the_build_script_watches_every_input_of_the_entrypoint() {
    let watched: Vec<&str> = env!("PROXENOS_ENTRYPOINT_INPUTS").split(';').collect();
    for input in [
        "crates/proxenos-agent-entrypoint/src",
        "crates/proxenos-agent-entrypoint/Cargo.toml",
        "crates/proxenos-proto/src",
        "crates/proxenos-proto/build.rs",
        "crates/proxenos-proto/Cargo.toml",
        "proto",
        "Cargo.lock",
        "Cargo.toml",
    ] {
        assert!(
            watched.contains(&input),
            "a change in {input} would leave an old entrypoint in the image; watched: {watched:?}"
        );
    }
    // Cargo runs the script on every build for a path that does not exist.
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for path in watched {
        assert!(workspace.join(path).exists(), "{path} does not exist");
    }
}

#[test]
fn the_build_script_watches_what_the_guest_builds_share() {
    let watched: Vec<&str> = env!("PROXENOS_GUEST_BUILD_INPUTS").split(';').collect();
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for input in [
        "assets/guest-trust-check.sh",
        "assets/guest-apt-snapshot.sh",
        "assets/guest-release.sh",
        "assets/guest-snapshot",
        "assets/guest-tools/Containerfile",
        "rust-toolchain.toml",
    ] {
        assert!(
            watched.contains(&input),
            "a change in {input} would leave an old guest image in proxd; watched: {watched:?}"
        );
    }
    // Cargo runs the script on every build for a path that does not exist.
    for path in watched {
        assert!(workspace.join(path).exists(), "{path} does not exist");
    }
}
