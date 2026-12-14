// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Real-keychain smoke tests for [`KeyringBackend`].
//!
//! All tests in this file are `#[ignore]`-gated by default — they
//! touch the user's actual OS keychain (macOS Keychain, Linux/WSL
//! Secret Service). To run them explicitly:
//!
//! ```text
//! cargo test -p proxenos-credentials --test integration keyring_smoke -- --ignored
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
    "smoke-rotate",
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

/// M2b (repo-correctness hardening), the LIVE arm — the assertion
/// `broker_writes.rs::rotate_replaces_secret_bytes_in_backend` declined to
/// make ("a probe via the broker's own get_metadata won't help").
///
/// This replays exactly what `Broker::enroll` → `Broker::rotate` does against
/// the real keychain: `put` a raw hint, keep put's RETURN value as the stored
/// reference (that is what `insert_credential` persists), then `put` the
/// STORED reference again and read back through it.
///
/// Pre-fix, the second `put` derived `cred-cred-smoke-rotate` — a second
/// keychain item — so the read through the stored reference returned the OLD
/// bytes while `rotate` reported success and audited `credential.rotated`. The
/// orphan holding the NEW plaintext was invisible to `reconcile`, which probes
/// `get(&backend_ref.reference)` and never enumerates accounts.
///
/// The pure twin of this assertion lives in
/// `keyring.rs::account_for_is_idempotent_so_a_rotate_reuses_the_enrolled_account`
/// and runs in the DEFAULT gate — this file is `#[ignore]`d, which is precisely
/// why the defect survived here (`docs/future/0074:294-340`).
#[tokio::test]
#[ignore = "touches real OS keychain — run with --ignored"]
async fn rotate_through_the_stored_reference_overwrites_the_live_account() {
    let backend = test_backend();
    let _ = backend.delete("smoke-rotate").await;

    // enroll: put(raw hint) -> the reference the broker persists.
    let stored = backend
        .put("smoke-rotate", &Secret::new(b"first-secret".to_vec()))
        .await
        .expect("enroll put");
    assert_eq!(stored, "cred-smoke-rotate");

    // rotate: put(the STORED reference) -> must name the SAME account.
    let after_rotate = backend
        .put(&stored, &Secret::new(b"rotated-secret".to_vec()))
        .await
        .expect("rotate put");
    assert_eq!(
        after_rotate, stored,
        "rotate must return the enrolled account, never cred-cred-*"
    );

    // The read every consumer performs — through the STORED reference.
    let got = backend.get(&stored).await.expect("get");
    assert_eq!(
        got.as_bytes(),
        b"rotated-secret",
        "the live account must hold the ROTATED bytes"
    );

    // And no orphan was minted beside it.
    assert!(
        matches!(
            backend.get("cred-cred-smoke-rotate").await.unwrap_err(),
            BackendError::NotFound
        ),
        "a double-prefixed orphan must not exist"
    );

    let _ = backend.delete(&stored).await;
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
    assert_eq!(SMOKE_ACCOUNTS.len(), 5);
    for name in SMOKE_ACCOUNTS {
        assert!(name.starts_with("smoke-"), "got {name}");
    }
}
