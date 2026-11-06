// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Bakes the iroh / noq / iroh-relay versions this build resolved into the
//! binary, read from the lock it built against, so every role can report
//! what it really runs (run.sh asserts it per cell).

fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir");
    let lock = std::fs::read_to_string(format!("{dir}/Cargo.lock")).expect("Cargo.lock beside the manifest");
    for (krate, var) in [("iroh", "PEER_IROH"), ("noq", "PEER_NOQ"), ("iroh-relay", "PEER_IROH_RELAY")] {
        let want = format!("name = \"{krate}\"\nversion = \"");
        let mut hits = lock.match_indices(&want);
        let (at, _) = hits.next().unwrap_or_else(|| panic!("{krate} not in the lock"));
        assert!(hits.next().is_none(), "two {krate} versions in one lock");
        let rest = &lock[at + want.len()..];
        let version = &rest[..rest.find('"').expect("closing quote")];
        println!("cargo:rustc-env={var}={version}");
    }
    println!("cargo:rerun-if-changed=Cargo.lock");
}
