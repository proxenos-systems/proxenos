// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Real-keychain smoke tests for [`KeyringBackend`].
//!
//! All tests in this file are `#[ignore]`-gated by default — they
//! touch the user's actual OS keychain (macOS Keychain, Linux/WSL
//! Secret Service). To run them explicitly:
//!
//! ```text
//! cargo test -p proxenos-credentials --test keyring_smoke -- --ignored
//! ```
//!
//! The tests use service name `"proxenos-test"` (`TEST_SERVICE`) so
//! that any cruft they leave is segregated from production
//! `"proxenos"` entries. After running, clean up via:
//!
//! ```text
//! cargo run -p proxenos-doctor -- clean-test
//! ```
//!
//! macOS first-run: an unsigned dev build will prompt for keychain
//! access on first read; click "Always Allow" to silence the
//! prompts for the remainder of that build.

use proxenos_credentials::backend::{KeyringBackend, StorageBackend, TEST_SERVICE};
use proxenos_credentials::{BackendError, Secret};

/// Account-name suffixes the smoke tests touch. Listed here (and
/// duplicated as a public constant in `proxenos-doctor`) so the
/// cleanup tool knows what to wipe.
const SMOKE_ACCOUNTS: &[&str] = &[
    "smoke-roundtrip",
    "smoke-overwrite",
    "smoke-binary",
    "smoke-delete-idempotent",
];

fn test_backend() -> KeyringBackend {
    KeyringBackend::with_service(TEST_SERVICE.to_string())
}

#[tokio::test]
#[ignore = "touches real OS keychain — run with --ignored"]
async fn round_trip_against_real_keychain() {
    let backend = test_backend();
    // Best-effort cleanup before, in case a prior failed run left
    // cruft.
    let _ = backend.delete("smoke-roundtrip").await;

    let stored = backend
        .put(
            "smoke-roundtrip",
            &Secret::new(b"smoke-test-token".to_vec()),
        )
        .await
        .expect("put");
    assert!(stored.starts_with("cred-"), "got {stored}");

    let got = backend.get(&stored).await.expect("get");
    assert_eq!(got.as_bytes(), b"smoke-test-token");

    backend.delete(&stored).await.expect("delete");
    assert!(matches!(
        backend.get(&stored).await.unwrap_err(),
        BackendError::NotFound
    ));
}

#[tokio::test]
#[ignore = "touches real OS keychain — run with --ignored"]
async fn double_put_overwrites_existing_entry() {
    let backend = test_backend();
    let _ = backend.delete("smoke-overwrite").await;

    backend
        .put("smoke-overwrite", &Secret::new(b"first".to_vec()))
        .await
        .expect("put first");
    backend
        .put("smoke-overwrite", &Secret::new(b"second".to_vec()))
        .await
        .expect("put second");

    let got = backend.get("smoke-overwrite").await.expect("get");
    assert_eq!(got.as_bytes(), b"second");

    let _ = backend.delete("smoke-overwrite").await;
}

#[tokio::test]
#[ignore = "touches real OS keychain — run with --ignored"]
async fn binary_round_trip_handles_non_utf8_bytes() {
    // SSH private keys, X.509 DER blobs, etc. are non-UTF-8 binary.
    // Confirm the keyring crate's binary path handles them — but
    // skip the full-range assertion if the live backend isn't
    // actually binary-safe. KDE Plasma's `secretservicecompat`
    // shim on top of KWallet stores values via `QString`, so any
    // byte >= 0x80 round-trips as U+FFFD; the keyring crate uses
    // the byte-array D-Bus API correctly, the corruption is
    // server-side. macOS Keychain and GNOME Keyring are
    // binary-safe. See docs/architecture/credentials.md
    // "Verified on Linux".
    let backend = test_backend();
    let _ = backend.delete("smoke-binary").await;
    let _ = backend.delete("smoke-binary-probe").await;

    backend
        .put("smoke-binary-probe", &Secret::new(vec![0xFFu8]))
        .await
        .expect("probe put");
    let probed = backend.get("smoke-binary-probe").await.expect("probe get");
    let _ = backend.delete("smoke-binary-probe").await;
    if probed.as_bytes() != [0xFFu8] {
        eprintln!(
            "binary_round_trip_handles_non_utf8_bytes: backend is not binary-safe \
             (got {:?} for [0xFF]); skipping full-range assertion",
            probed.as_bytes()
        );
        return;
    }

    let bytes: Vec<u8> = (0u8..=255).collect();
    backend
        .put("smoke-binary", &Secret::new(bytes.clone()))
        .await
        .expect("put");

    let got = backend.get("smoke-binary").await.expect("get");
    assert_eq!(got.as_bytes(), bytes.as_slice());

    let _ = backend.delete("smoke-binary").await;
}

#[tokio::test]
#[ignore = "touches real OS keychain — run with --ignored"]
async fn delete_is_idempotent_on_real_backend() {
    let backend = test_backend();
    // Delete a never-stored reference must succeed (startup
    // reconciliation calls delete defensively).
    backend
        .delete("smoke-delete-idempotent")
        .await
        .expect("delete");
    backend
        .delete("smoke-delete-idempotent")
        .await
        .expect("delete");
}

/// Document the smoke-test accounts so a reader can correlate this
/// list with `proxenos-doctor clean-test`'s sweep set.
#[test]
fn smoke_accounts_documented() {
    assert_eq!(SMOKE_ACCOUNTS.len(), 4);
    for name in SMOKE_ACCOUNTS {
        assert!(name.starts_with("smoke-"), "got {name}");
    }
}
