// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! coord-cache — the untrusted signed-state cache (H9). Holds NO signing key; it
//! only redistributes phone-root-signed {authorized certs, revocation list}. The
//! H9 scenario drives the provision -> dial -> admit and revoke -> refuse flows
//! against the library `coord` type in-process; this bin is a placeholder entry
//! point until H9 lands.

fn main() {
    println!("coord-cache: untrusted signed-state redistribution (see `proxd-mesh-probe h9`)");
    println!("holds no signing key; only relays phone-root-signed certs + revocation list");
}
