// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Storage backends for credential bytes.
//!
//! The broker writes secret bytes to a [`StorageBackend`] and reads
//! them back via opaque references. Production uses a `KeyringBackend`
//! (milestone 3.3); tests use a `MemoryBackend` (milestone 3.2,
//! gated behind the `test-memory-backend` feature).

use crate::error::BackendError;
use crate::secret::Secret;
use async_trait::async_trait;

pub mod keyring;
pub use keyring::{KeyringBackend, PRODUCTION_SERVICE, TEST_SERVICE};

#[cfg(any(feature = "test-memory-backend", test))]
pub mod memory;

#[cfg(any(feature = "test-memory-backend", test))]
pub use memory::MemoryBackend;

/// A storage backend the broker uses to persist secret bytes by
/// opaque reference.
///
/// Backends are responsible for OS-level confidentiality: the
/// production keyring backend stores into the user's keychain;
/// tests use an in-memory implementation. The broker never inspects
/// the reference string; it is opaque to everything except the
/// backend that produced it.
#[async_trait]
pub trait StorageBackend: Send + Sync + std::fmt::Debug {
    /// Store a secret in the backend, returning the opaque reference
    /// the broker should record in the metadata layer. `ref_hint`
    /// suggests an account-style identifier (typically the
    /// stringified credential UUID); backends may use it verbatim or
    /// derive their own.
    async fn put(&self, ref_hint: &str, secret: &Secret) -> Result<String, BackendError>;

    /// Retrieve a secret previously stored by `put`. Returns
    /// [`BackendError::NotFound`] if no entry matches the reference.
    async fn get(&self, reference: &str) -> Result<Secret, BackendError>;

    /// Delete a secret. Idempotent: deleting a non-existent reference
    /// returns `Ok(())` rather than [`BackendError::NotFound`], so
    /// startup reconciliation can call it without double-checking.
    async fn delete(&self, reference: &str) -> Result<(), BackendError>;

    /// Short, stable identifier for the backend kind. Used in audit
    /// payloads and the `credentials.backend_kind` column.
    fn kind(&self) -> &'static str;
}
