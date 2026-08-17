// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! In-memory [`StorageBackend`] implementation for unit tests, e2e
//! tests, and any code path that should not touch the OS keychain.
//!
//! Gated behind the `test-memory-backend` feature. Production builds
//! never enable this feature; the daemon's `--backend` CLI flag in
//! 3.8 only exposes it when compiled with the feature on.

use crate::error::BackendError;
use crate::secret::Secret;
use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::Mutex;
use zeroize::Zeroizing;

use super::StorageBackend;

/// In-memory backend keyed by the broker-supplied reference. Bytes
/// are wrapped in `Zeroizing` so dropping the backend (or replacing
/// an entry) wipes the underlying allocation, mirroring the
/// production keyring backend's "secret leaves memory at drop"
/// guarantee.
///
/// The internal `Mutex` is `std::sync::Mutex` rather than
/// `tokio::sync::Mutex` because the lock is held only across simple
/// `HashMap` operations — no awaits, no contention with async
/// runtime tasks. `lock()` is allowed to block briefly in the trait
/// methods because the critical section is constant-time.
#[derive(Default)]
pub struct MemoryBackend {
    inner: Mutex<HashMap<String, Zeroizing<Vec<u8>>>>,
}

impl MemoryBackend {
    /// Construct an empty backend.
    pub fn new() -> Self {
        Self::default()
    }
}

impl std::fmt::Debug for MemoryBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Number of entries is benign metadata; bytes are still redacted.
        let entries = self.inner.lock().map(|g| g.len()).unwrap_or(0);
        f.debug_struct("MemoryBackend")
            .field("entries", &entries)
            .finish()
    }
}

#[async_trait]
impl StorageBackend for MemoryBackend {
    async fn put(&self, ref_hint: &str, secret: &Secret) -> Result<String, BackendError> {
        let reference = ref_hint.to_string();
        let bytes = Zeroizing::new(secret.as_bytes().to_vec());
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| BackendError::Other("memory backend mutex poisoned".to_string()))?;
        guard.insert(reference.clone(), bytes);
        Ok(reference)
    }

    async fn get(&self, reference: &str) -> Result<Secret, BackendError> {
        let guard = self
            .inner
            .lock()
            .map_err(|_| BackendError::Other("memory backend mutex poisoned".to_string()))?;
        let entry = guard.get(reference).ok_or(BackendError::NotFound)?;
        Ok(Secret::new(entry.to_vec()))
    }

    async fn delete(&self, reference: &str) -> Result<(), BackendError> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| BackendError::Other("memory backend mutex poisoned".to_string()))?;
        guard.remove(reference);
        Ok(())
    }

    fn kind(&self) -> &'static str {
        "memory"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn put_get_round_trip() {
        let backend = MemoryBackend::new();
        let reference = backend
            .put("cred-1", &Secret::new(b"hello".to_vec()))
            .await
            .unwrap();
        assert_eq!(reference, "cred-1");
        let got = backend.get("cred-1").await.unwrap();
        assert_eq!(got.as_bytes(), b"hello");
    }

    #[tokio::test]
    async fn get_returns_not_found_for_missing_reference() {
        let backend = MemoryBackend::new();
        let err = backend.get("missing").await.unwrap_err();
        assert!(matches!(err, BackendError::NotFound), "got {err:?}");
    }

    #[tokio::test]
    async fn double_put_overwrites() {
        let backend = MemoryBackend::new();
        backend
            .put("cred-1", &Secret::new(b"first".to_vec()))
            .await
            .unwrap();
        backend
            .put("cred-1", &Secret::new(b"second".to_vec()))
            .await
            .unwrap();
        let got = backend.get("cred-1").await.unwrap();
        assert_eq!(got.as_bytes(), b"second");
    }

    #[tokio::test]
    async fn delete_then_get_returns_not_found() {
        let backend = MemoryBackend::new();
        backend
            .put("cred-1", &Secret::new(b"bye".to_vec()))
            .await
            .unwrap();
        backend.delete("cred-1").await.unwrap();
        let err = backend.get("cred-1").await.unwrap_err();
        assert!(matches!(err, BackendError::NotFound), "got {err:?}");
    }

    #[tokio::test]
    async fn delete_is_idempotent() {
        let backend = MemoryBackend::new();
        // Deleting a never-stored reference returns Ok per the trait
        // contract — startup reconciliation relies on this.
        backend.delete("never-existed").await.unwrap();
    }

    #[tokio::test]
    async fn kind_is_memory() {
        let backend = MemoryBackend::new();
        assert_eq!(backend.kind(), "memory");
    }

    #[tokio::test]
    async fn debug_reports_entry_count() {
        let backend = MemoryBackend::new();
        assert!(format!("{backend:?}").contains("entries: 0"));
        backend
            .put("cred-1", &Secret::new(b"x".to_vec()))
            .await
            .unwrap();
        let formatted = format!("{backend:?}");
        assert!(formatted.contains("MemoryBackend"), "{formatted}");
        assert!(formatted.contains("entries: 1"), "{formatted}");
    }
}
