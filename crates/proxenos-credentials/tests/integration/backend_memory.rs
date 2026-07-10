// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Integration tests for the in-memory `StorageBackend`. Exercises
//! the trait via `dyn StorageBackend` so this file fails to compile
//! if the trait ever loses dyn-compatibility.

#![cfg(feature = "test-memory-backend")]

use proxenos_credentials::Secret;
use proxenos_credentials::backend::{MemoryBackend, StorageBackend};

// NOTE: the plain put/get round-trip and `.kind()` are covered by the inline
// unit tests in `src/backend/memory.rs`; this file keeps only what those cannot
// reach — `dyn StorageBackend` dyn-compatibility plus reference isolation and
// concurrent access.

#[tokio::test]
async fn many_credentials_isolated_by_reference() {
    let backend: Box<dyn StorageBackend> = Box::new(MemoryBackend::new());

    for i in 0..32u32 {
        let r = format!("cred-{i:04}");
        let payload = format!("secret-payload-{i}");
        backend
            .put(&r, &Secret::new(payload.into_bytes()))
            .await
            .unwrap();
    }

    for i in 0..32u32 {
        let r = format!("cred-{i:04}");
        let expected = format!("secret-payload-{i}");
        let got = backend.get(&r).await.unwrap();
        assert_eq!(got.as_bytes(), expected.as_bytes());
    }
}

#[tokio::test]
async fn concurrent_put_get_does_not_lose_data() {
    use std::sync::Arc;

    let backend: Arc<dyn StorageBackend> = Arc::new(MemoryBackend::new());
    let mut handles = Vec::new();

    for i in 0..16u32 {
        let backend = Arc::clone(&backend);
        handles.push(tokio::spawn(async move {
            let r = format!("cred-{i:02}");
            let payload = format!("payload-{i}");
            backend
                .put(&r, &Secret::new(payload.into_bytes()))
                .await
                .unwrap();
            let got = backend.get(&r).await.unwrap();
            assert_eq!(got.as_bytes(), format!("payload-{i}").as_bytes());
        }));
    }

    for h in handles {
        h.await.unwrap();
    }
}
