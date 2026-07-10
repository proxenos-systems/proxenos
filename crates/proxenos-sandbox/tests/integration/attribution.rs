// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Tests for [`proxenos_sandbox::Attribution`] — the in-memory
//! peer-to-sandbox maps the registry composition (4.7) consults
//! after peer-credential verification.

use proxenos_sandbox::Attribution;
use proxenos_types::SandboxId;
use std::sync::Arc;
use uuid::Uuid;

fn sb() -> SandboxId {
    SandboxId(Uuid::new_v4())
}

#[tokio::test]
async fn pid_register_lookup_unregister_round_trip() {
    let attr = Attribution::new();
    let s = sb();

    assert_eq!(attr.lookup_pid(1234).await, None);

    attr.register_pid(1234, s).await;
    assert_eq!(attr.lookup_pid(1234).await, Some(s));

    attr.unregister_pid(1234).await;
    assert_eq!(attr.lookup_pid(1234).await, None);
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
async fn pid_re_registration_replaces_previous_mapping() {
    // Pids are reused over time. If a sandbox was hard-killed and
    // its `unregister_pid` missed, the next register for the same
    // pid should win cleanly.
    let attr = Attribution::new();
    let s1 = sb();
    let s2 = sb();

    attr.register_pid(42, s1).await;
    attr.register_pid(42, s2).await;
    assert_eq!(attr.lookup_pid(42).await, Some(s2));
}

#[tokio::test]
async fn unregister_unknown_pid_is_silent_noop() {
    let attr = Attribution::new();
    attr.unregister_pid(99999).await;
    attr.unregister_vsock(99999).await;
    // Reaching this point without panicking is the assertion.
}

#[tokio::test]
async fn pid_and_vsock_maps_are_independent() {
    let attr = Attribution::new();
    let s_pid = sb();
    let s_vsock = sb();

    attr.register_pid(100, s_pid).await;
    attr.register_vsock(100, s_vsock).await;

    assert_eq!(attr.lookup_pid(100).await, Some(s_pid));
    assert_eq!(attr.lookup_vsock(100).await, Some(s_vsock));

    attr.unregister_pid(100).await;
    assert_eq!(attr.lookup_pid(100).await, None);
    assert_eq!(attr.lookup_vsock(100).await, Some(s_vsock));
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
            attr_w.register_pid(i as i32, s).await;
        }));
    }
    for i in 0..n {
        let attr_r = attr.clone();
        handles.push(tokio::spawn(async move {
            let _ = attr_r.lookup_pid(i as i32).await;
        }));
    }
    for i in 0..n {
        let attr_u = attr.clone();
        handles.push(tokio::spawn(async move {
            attr_u.unregister_pid(i as i32).await;
        }));
    }

    for h in handles {
        h.await.unwrap();
    }

    // After unregister-everything, no pid should be findable.
    for i in 0..n {
        assert_eq!(attr.lookup_pid(i as i32).await, None);
    }
}
