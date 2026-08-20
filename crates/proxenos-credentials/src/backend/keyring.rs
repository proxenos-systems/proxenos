// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! [`StorageBackend`] implementation backed by the OS keychain via
//! the `keyring` crate.
//!
//! This is the production backend. macOS uses the `Security`
//! framework (login keychain); Linux/WSL uses Secret Service over
//! D-Bus. The `keyring` crate's blocking calls are wrapped in
//! `tokio::task::spawn_blocking` so the broker's async surface is
//! preserved.
//!
//! # Service-name segregation
//!
//! Each backend instance carries a service name. Production code
//! uses `"proxenos"`; the `#[ignore]`-gated test suite in this crate
//! uses `"proxenos-test"`; the `proxenos-doctor clean-test`
//! subcommand wipes only `"proxenos-test"` by default. The two
//! buckets never collide because Apple/Secret Service namespace
//! items by `(service, account)` — a `"proxenos"` and
//! `"proxenos-test"` entry with the same account UUID are different
//! items.
//!
//! # Binary-safety on Linux
//!
//! KDE Plasma's `secretservicecompat` shim (the freedesktop Secret
//! Service implementation that ships in front of KWallet on Aurora
//! / Kinoite / similar) stores values via `QString` and is **not**
//! binary-safe — bytes `>= 0x80` round-trip as U+FFFD. The keyring
//! crate is already using the byte-array D-Bus API correctly; the
//! corruption is server-side. GNOME Keyring and macOS Keychain are
//! both binary-safe. v1 credential kinds (`api_key`, `oauth_token`,
//! `ssh_private_key` (PEM), `username_password`, `generic`) are all
//! ASCII or base64 in practice, so this is documented but not
//! mitigated. See `docs/architecture/credentials.md` "Verified on
//! Linux".

use crate::backend::StorageBackend;
use crate::error::BackendError;
use crate::secret::Secret;
use async_trait::async_trait;
use zeroize::Zeroizing;

/// Service name used by the production daemon.
pub const PRODUCTION_SERVICE: &str = "proxenos";

/// Service name used by the `#[ignore]`-gated keyring smoke tests.
pub const TEST_SERVICE: &str = "proxenos-test";

/// The v1 keychain-account prefix. `proxenos-doctor`'s cleanup and the
/// reconcile probe both rely on it.
const ACCOUNT_PREFIX: &str = "cred-";

/// Production [`StorageBackend`] backed by the OS keychain.
pub struct KeyringBackend {
    service: String,
}

impl KeyringBackend {
    /// Construct a backend using the default production service name
    /// (`"proxenos"`).
    pub fn new() -> Self {
        Self::with_service(PRODUCTION_SERVICE.to_string())
    }

    /// Construct a backend using the supplied service name. The
    /// `proxenos-doctor` CLI calls this with `"proxenos-test"` for
    /// cleanup operations; the `#[ignore]` tests do the same.
    pub fn with_service(service: String) -> Self {
        Self { service }
    }

    /// Service name this backend operates under. Useful for audit
    /// payloads and diagnostics.
    pub fn service(&self) -> &str {
        &self.service
    }

    /// Format the keyring account name for a given reference. The
    /// `cred-` prefix matches the v1 convention; reconciliation and
    /// cleanup code rely on it.
    ///
    /// **IDEMPOTENT, and that is load-bearing.** `put` returns the formatted
    /// account, and the broker persists that return value as
    /// `backend_ref.reference` — so the very next call (`rotate`, `get`,
    /// `delete`) hands back a string that is ALREADY prefixed. Formatting it a
    /// second time would name a different keychain item. The reference is
    /// deliberately OPAQUE to the broker, so the broker cannot be the one to
    /// know this; the knowledge belongs here, in the one function all four
    /// call sites go through.
    ///
    /// Pure and `pub(crate)` so it is unit-testable without an OS keychain —
    /// the `#[ignore]`-gated smoke tests are the live arm, not the only arm
    /// (see `docs/future/0074`, which recorded that `put`/`delete` mutants
    /// survive the default sweep for exactly that reason).
    pub(crate) fn account_for(reference: &str) -> String {
        if reference.starts_with(ACCOUNT_PREFIX) {
            reference.to_string()
        } else {
            format!("{ACCOUNT_PREFIX}{reference}")
        }
    }
}

impl Default for KeyringBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for KeyringBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyringBackend")
            .field("service", &self.service)
            .finish()
    }
}

fn map_keyring_err(e: keyring::Error) -> BackendError {
    use keyring::Error as KE;
    match e {
        KE::NoEntry => BackendError::NotFound,
        KE::PlatformFailure(inner) => BackendError::Unavailable(inner.to_string()),
        // Locked Secret Service or macOS Keychain ACL refusal lands
        // here. Map to PermissionDenied so the broker can surface a
        // clear "unavailable" wire error.
        KE::NoStorageAccess(_inner) => BackendError::PermissionDenied,
        // Bad UTF-8 / too-long / invalid / ambiguous: the keyring
        // crate's Error enum is non_exhaustive so a single Other arm
        // keeps the platform message verbatim for diagnostics.
        other => BackendError::Other(other.to_string()),
    }
}

#[async_trait]
impl StorageBackend for KeyringBackend {
    async fn put(&self, ref_hint: &str, secret: &Secret) -> Result<String, BackendError> {
        let account = Self::account_for(ref_hint);
        let service = self.service.clone();
        // Build the byte-buffer to hand the keyring crate. The
        // closure takes ownership; we wrap in `Zeroizing` so the
        // buffer wipes on drop even if the closure panics.
        let bytes = Zeroizing::new(secret.as_bytes().to_vec());
        let account_for_return = account.clone();

        tokio::task::spawn_blocking(move || -> Result<(), BackendError> {
            let entry = keyring::Entry::new(&service, &account).map_err(map_keyring_err)?;
            entry
                .set_secret(bytes.as_slice())
                .map_err(map_keyring_err)?;
            // bytes drops here; Zeroizing wipes it.
            drop(bytes);
            Ok(())
        })
        .await
        .map_err(|e| BackendError::Other(format!("blocking task join: {e}")))??;

        Ok(account_for_return)
    }

    async fn get(&self, reference: &str) -> Result<Secret, BackendError> {
        // Production callers pass the full account name back (because `put`
        // returned the formatted account, not the raw hint); internal callers
        // may pass the unformatted hint. `account_for` handles both — it is
        // the ONE derivation, and it is idempotent.
        let account = Self::account_for(reference);
        let service = self.service.clone();

        let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, BackendError> {
            let entry = keyring::Entry::new(&service, &account).map_err(map_keyring_err)?;
            entry.get_secret().map_err(map_keyring_err)
        })
        .await
        .map_err(|e| BackendError::Other(format!("blocking task join: {e}")))??;

        Ok(Secret::new(bytes))
    }

    async fn delete(&self, reference: &str) -> Result<(), BackendError> {
        let account = Self::account_for(reference);
        let service = self.service.clone();

        tokio::task::spawn_blocking(move || -> Result<(), BackendError> {
            let entry = keyring::Entry::new(&service, &account).map_err(map_keyring_err)?;
            match entry.delete_credential() {
                Ok(()) => Ok(()),
                // Idempotent delete: missing entry is success.
                Err(keyring::Error::NoEntry) => Ok(()),
                Err(other) => Err(map_keyring_err(other)),
            }
        })
        .await
        .map_err(|e| BackendError::Other(format!("blocking task join: {e}")))??;

        Ok(())
    }

    fn kind(&self) -> &'static str {
        "keyring"
    }
}

// `put`/`get`/`delete` touch the real OS keychain (spawn_blocking +
// `keyring::Entry`) and are only exercised by the `#[ignore]`-gated smoke
// tests in tests/integration/keyring_smoke.rs — a FALSE survivor here for
// mutations on those three, not a gap: they need `--ignored` (or a devbox
// with a real keychain) to run at all. Everything below touches no OS
// keychain state, so it is tested directly.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_service_and_service_round_trip() {
        let b = KeyringBackend::with_service("custom-service".to_string());
        assert_eq!(b.service(), "custom-service");
    }

    #[test]
    fn new_uses_the_production_service_name() {
        let b = KeyringBackend::new();
        assert_eq!(b.service(), PRODUCTION_SERVICE);
    }

    #[test]
    fn account_for_applies_the_cred_prefix() {
        assert_eq!(KeyringBackend::account_for("abc-123"), "cred-abc-123");
    }

    /// M2b (repo-correctness hardening). `Broker::enroll` calls
    /// `put(&cred_id.to_string())` and PERSISTS put's return value as
    /// `backend_ref.reference` — i.e. `cred-<uuid>`. `Broker::rotate` then
    /// hands that already-canonical reference straight back into `put`.
    ///
    /// With an unconditional `format!("cred-{reference}")`, rotate wrote to a
    /// SECOND keychain item, `cred-cred-<uuid>`, and returned `Ok` +
    /// `credential.rotated`, while `get`/`delete` (which WERE prefix-guarded)
    /// kept resolving the original account with the OLD bytes. The orphan
    /// holding the new plaintext is invisible to `reconcile`, which probes
    /// `get(&backend_ref.reference)` and never enumerates keychain accounts.
    ///
    /// The derivation is therefore idempotent IN THE BACKEND — the broker must
    /// keep treating the reference as opaque, so it cannot be the layer that
    /// knows about the prefix.
    ///
    /// This test is deliberately NOT keyring-gated. `docs/future/0074:294-340`
    /// recorded that the `put`/`delete` mutants survive the mutation sweep
    /// because the only end-to-end coverage is `#[ignore]`d behind a real OS
    /// keychain — which is exactly why the defect sat in those lines
    /// undetected.
    #[test]
    fn account_for_is_idempotent_so_a_rotate_reuses_the_enrolled_account() {
        let enrolled = KeyringBackend::account_for("d0c5ba1e-0000-4000-8000-000000000001");
        assert_eq!(enrolled, "cred-d0c5ba1e-0000-4000-8000-000000000001");
        // The exact call `rotate` makes: put(&backend_ref.reference), where
        // that reference IS `put`'s own earlier return value.
        assert_eq!(
            KeyringBackend::account_for(&enrolled),
            enrolled,
            "a rotate must overwrite the LIVE account, never mint cred-cred-*"
        );
        // Idempotence at any depth — the property, not one instance of it.
        assert_eq!(KeyringBackend::account_for(&enrolled), enrolled);
    }

    /// Corollary: every one of the four call sites derives the SAME account
    /// from either form of the reference, so no reader can drift from the
    /// writer again.
    #[test]
    fn every_reference_form_resolves_to_one_account() {
        let raw = "abc-123";
        let formatted = "cred-abc-123";
        assert_eq!(KeyringBackend::account_for(raw), formatted);
        assert_eq!(KeyringBackend::account_for(formatted), formatted);
    }

    #[test]
    fn debug_names_the_service() {
        let b = KeyringBackend::with_service("dbg-service".to_string());
        let formatted = format!("{b:?}");
        assert!(formatted.contains("KeyringBackend"), "{formatted}");
        assert!(formatted.contains("dbg-service"), "{formatted}");
    }

    #[test]
    fn kind_is_keyring() {
        let b = KeyringBackend::new();
        assert_eq!(StorageBackend::kind(&b), "keyring");
    }
}
