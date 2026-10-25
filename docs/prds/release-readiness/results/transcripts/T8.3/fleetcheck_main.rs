// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// T8.3 clause-1 read: the scratch `fleetcheck` binary's main.rs, built with a
// path dependency on crates/proxenos-mesh-cert (not a workspace member).
// Read-only: decode a copied snapshot and run each cert through verify_cert at
// the given clock (default: now). Prints one line per cert.
use prost::Message;
use proxenos_mesh_cert::{
    AuthorizedSet, MEMBER_CERT_CLOCK_SKEW_SECS, MEMBER_CERT_MAX_REMAINING_LIFE_SECS,
    SignedSnapshot, SnapshotPayload, VerifierPolicy, verify_cert,
};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let snap = std::fs::read(&a[1]).unwrap();
    let root = std::fs::read(&a[2]).unwrap();
    let now: u64 = a.get(3).map(|s| s.parse().unwrap()).unwrap_or_else(|| {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
    });
    let s = SignedSnapshot::decode(snap.as_slice()).unwrap();
    let p = SnapshotPayload::decode(s.payload.as_slice()).unwrap();
    println!("now={now} epoch={} certs={} ceiling_secs={}", p.epoch, p.certs.len(),
        MEMBER_CERT_MAX_REMAINING_LIFE_SECS + MEMBER_CERT_CLOCK_SKEW_SECS);
    for c in &p.certs {
        match verify_cert(c, &root, now, VerifierPolicy::Production) {
            Ok(cp) => println!("PASS device={} not_before={} not_after={} remaining_secs={} remaining_days={:.2}",
                cp.device_uuid, cp.not_before_unix, cp.not_after_unix,
                cp.not_after_unix - now, (cp.not_after_unix - now) as f64 / 86400.0),
            Err(e) => println!("FAIL {e:?}"),
        }
    }
    let set = AuthorizedSet::from_snapshot(&s, &root, now, VerifierPolicy::Production).unwrap();
    println!("set members={} heal_due_now={}", set.len(), set.ceiling_heal_due(now));
}
