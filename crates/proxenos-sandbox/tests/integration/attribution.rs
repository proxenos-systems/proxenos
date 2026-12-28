// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Tests for [`proxenos_sandbox::Attribution`] — the in-memory
//! CID-to-sandbox map that the registry (4.7) and the backends share.

use proxenos_sandbox::Attribution;
use proxenos_types::SandboxId;
use std::sync::Arc;
use uuid::Uuid;

fn sb() -> SandboxId {
    SandboxId(Uuid::new_v4())
}

#[tokio::test]
async fn vsock_register_lookup_unregister_round_trip() {
    let attr = Attribution::new();
    let s = sb();

    assert_eq!(attr.lookup_vsock(7).await, None);

    attr.register_vsock(7, s).await;
    assert_eq!(attr.lookup_vsock(7).await, Some(s));

    attr.unregister_vsock(7).await;
    assert_eq!(attr.lookup_vsock(7).await, None);
}

#[tokio::test]
async fn vsock_re_registration_replaces_previous_mapping() {
    // If a sandbox's `unregister_vsock` was missed, the next register for
    // the same CID should win cleanly.
    let attr = Attribution::new();
    let s1 = sb();
    let s2 = sb();

    attr.register_vsock(42, s1).await;
    attr.register_vsock(42, s2).await;
    assert_eq!(attr.lookup_vsock(42).await, Some(s2));
}

#[tokio::test]
async fn unregister_unknown_cid_is_silent_noop() {
    let attr = Attribution::new();
    attr.unregister_vsock(99999).await;
    // Reaching this point without panicking is the assertion.
}

#[tokio::test]
async fn concurrent_register_unregister_lookup_completes() {
    let attr = Arc::new(Attribution::new());
    let n: usize = 200;
    let mut handles = Vec::with_capacity(n * 3);

    for i in 0..n {
        let attr_w = attr.clone();
        let s = sb();
        handles.push(tokio::spawn(async move {
            attr_w.register_vsock(i as u32, s).await;
        }));
    }
    for i in 0..n {
        let attr_r = attr.clone();
        handles.push(tokio::spawn(async move {
            let _ = attr_r.lookup_vsock(i as u32).await;
        }));
    }
    for i in 0..n {
        let attr_u = attr.clone();
        handles.push(tokio::spawn(async move {
            attr_u.unregister_vsock(i as u32).await;
        }));
    }

    for h in handles {
        h.await.unwrap();
    }

    // After unregister-everything, no CID should be findable.
    for i in 0..n {
        assert_eq!(attr.lookup_vsock(i as u32).await, None);
    }
}
