//! [`Broker`] — the credential broker.
//!
//! Composes [`CredentialStore`] (metadata), a
//! `StorageBackend` (secret bytes; see [`crate::backend`]), an
//! `Arc<dyn CapabilityEngine>` (authorization), and an
//! `Arc<dyn AuditLog>` (audit emission). Every consequential operation
//! is gated by a Phase 2 [`CapabilityCheckPass`] and audited.
//!
//! # Backend-first ordering
//!
//! `enroll` and `rotate` write the secret to the storage backend
//! *before* the metadata insert/update. If the metadata write fails
//! after a successful backend write, the broker attempts a
//! compensating backend delete; if that *also* fails, startup
//! reconciliation (3.7) cleans up the orphan.
//!
//! # Per-credential serialization
//!
//! Concurrent `rotate` and `use_handle` (3.6) against the same
//! credential are serialized through a per-credential
//! `Arc<Mutex<()>>` held in a global map. `revoke` also acquires
//! the mutex so it doesn't pull the secret out from under an
//! in-flight `use_handle`. Once a credential is revoked and no
//! callers hold the Arc, the entry is swept from the map.

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use solenoid_audit::{AuditLog, build_event};
use solenoid_capabilities::{CapabilityCheckPass, CapabilityEngine, CapabilityGrant};
use solenoid_proto::audit as audit_proto;
use solenoid_types::{CredentialId, SessionId, UserId};
use sqlx::SqlitePool;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::sync::{Mutex, RwLock};
use uuid::Uuid;

use crate::backend::StorageBackend;
use crate::error::CredentialError;
use crate::secret::Secret;
use crate::store::{CredentialStore, credential_kind_str};
use crate::{Credential, CredentialKind};

/// The credential broker's public surface. Every method that mutates
/// state is gated by a Phase 2 capability pass and emits an audit
/// entry.
///
/// 3.5 ships `enroll` / `rotate` / `revoke` / `get_metadata` /
/// `list_for_user`. 3.6 will extend this trait with handle-issuance
/// and use methods.
#[async_trait]
pub trait Broker: Send + Sync + std::fmt::Debug {
    /// Enroll a new credential. The caller has already verified that
    /// `manage_pass` authorizes a `CredentialManage` grant (the
    /// dispatch arm runs `engine.check` before invoking this).
    ///
    /// Backend-first ordering: backend `put` happens before the
    /// metadata insert. If the metadata insert fails, the broker
    /// attempts a compensating backend delete; if that also fails,
    /// 3.7's reconciliation handles the orphan.
    #[allow(clippy::too_many_arguments)]
    async fn enroll(
        &self,
        manage_pass: CapabilityCheckPass,
        owner: UserId,
        provider: String,
        kind: CredentialKind,
        label: String,
        scopes: Vec<String>,
        secret: Secret,
        expires_at: Option<OffsetDateTime>,
        actor_session: SessionId,
    ) -> Result<Credential, CredentialError>;

    /// Rotate the secret bytes for an existing credential. The
    /// metadata row is unchanged; only the backend entry is replaced.
    /// The caller has already verified `manage_pass` authorizes
    /// `CredentialManage`.
    async fn rotate(
        &self,
        manage_pass: CapabilityCheckPass,
        id: CredentialId,
        new_secret: Secret,
        actor_session: SessionId,
    ) -> Result<(), CredentialError>;

    /// Revoke a credential. Marks the metadata row revoked, deletes
    /// the backend entry, and emits `credential.revoked`. Subsequent
    /// `use_handle` calls (3.6) targeting handles backed by this
    /// credential will fail with [`CredentialError::Revoked`].
    async fn revoke(
        &self,
        manage_pass: CapabilityCheckPass,
        id: CredentialId,
        reason: String,
        actor_session: SessionId,
    ) -> Result<(), CredentialError>;

    /// Fetch a credential's metadata by id. Returns `None` if the
    /// credential does not exist.
    async fn get_metadata(&self, id: CredentialId) -> Result<Option<Credential>, CredentialError>;

    /// List active (non-revoked) credentials owned by `user`.
    async fn list_for_user(&self, user: UserId) -> Result<Vec<Credential>, CredentialError>;
}

/// Default [`Broker`] implementation.
pub struct BrokerImpl {
    store: CredentialStore,
    backend: Box<dyn StorageBackend>,
    capabilities: Arc<dyn CapabilityEngine>,
    audit: Arc<dyn AuditLog>,
    locks: Arc<RwLock<HashMap<CredentialId, Arc<Mutex<()>>>>>,
}

impl std::fmt::Debug for BrokerImpl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrokerImpl")
            .field("backend_kind", &self.backend.kind())
            .finish_non_exhaustive()
    }
}

impl BrokerImpl {
    /// Construct a new broker.
    pub fn new(
        pool: SqlitePool,
        backend: Box<dyn StorageBackend>,
        capabilities: Arc<dyn CapabilityEngine>,
        audit: Arc<dyn AuditLog>,
    ) -> Self {
        Self {
            store: CredentialStore::new(pool),
            backend,
            capabilities,
            audit,
            locks: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Discriminator for the configured backend (`"keyring"` /
    /// `"memory"`). Persisted in the `credentials.backend_kind`
    /// column so reconciliation can tell which backend produced an
    /// orphan.
    pub fn backend_kind(&self) -> &'static str {
        self.backend.kind()
    }

    /// Borrow the underlying capability engine. Used by the dispatch
    /// layer (3.8) to share one engine across the kernel and broker.
    pub fn capabilities(&self) -> &Arc<dyn CapabilityEngine> {
        &self.capabilities
    }

    /// Borrow the underlying audit log. Same rationale as
    /// [`Self::capabilities`].
    pub fn audit(&self) -> &Arc<dyn AuditLog> {
        &self.audit
    }

    /// Borrow the credential store. Internal to this crate (the
    /// reconciler in 3.7 and the handle paths in 3.6 read it).
    /// Allowed-dead-code in 3.5 because the consumers ship in 3.6.
    #[allow(dead_code)]
    pub(crate) fn store(&self) -> &CredentialStore {
        &self.store
    }

    /// Borrow the storage backend. Internal — handle paths and
    /// reconciliation read through this. Allowed-dead-code in 3.5
    /// for the same reason as `store()`.
    #[allow(dead_code)]
    pub(crate) fn backend(&self) -> &dyn StorageBackend {
        &*self.backend
    }

    /// Acquire (or create) the per-credential serialization mutex.
    /// Returns an `Arc<Mutex<()>>` whose `lock().await` serializes
    /// rotate/revoke against any concurrent `use_handle`. Callers
    /// must NOT hold the returned guard across an `await` other than
    /// the broker call itself.
    pub(crate) async fn acquire_lock(&self, id: CredentialId) -> Arc<Mutex<()>> {
        // Fast path: lock already exists.
        {
            let read = self.locks.read().await;
            if let Some(m) = read.get(&id) {
                return Arc::clone(m);
            }
        }
        // Slow path: create-or-get under write lock.
        let mut write = self.locks.write().await;
        write
            .entry(id)
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    /// Sweep a credential's lock entry from the map if no other
    /// callers hold a clone of the `Arc<Mutex<_>>`. Called by
    /// `revoke` after the revocation completes; bounded by the
    /// `RwLock` write guard so the strong_count check is sound.
    ///
    /// If a concurrent caller is still holding the Arc (the strong
    /// count is > 1), the entry stays and the next `revoke` call
    /// will retry the sweep. New callers after this point will
    /// create a fresh entry — safe because the credential is now
    /// revoked, so `use_handle` calls fail before reaching the
    /// backend.
    pub(crate) async fn sweep_lock(&self, id: CredentialId) {
        let mut write = self.locks.write().await;
        if let Some(arc) = write.get(&id) {
            if Arc::strong_count(arc) == 1 {
                write.remove(&id);
            }
        }
    }
}

#[async_trait]
impl Broker for BrokerImpl {
    async fn enroll(
        &self,
        manage_pass: CapabilityCheckPass,
        owner: UserId,
        provider: String,
        kind: CredentialKind,
        label: String,
        scopes: Vec<String>,
        secret: Secret,
        expires_at: Option<OffsetDateTime>,
        actor_session: SessionId,
    ) -> Result<Credential, CredentialError> {
        validate_pass_authorizes(&self.capabilities, &manage_pass, ManageOrUse::Manage).await?;

        let cred_id = CredentialId(Uuid::new_v4());
        let now = OffsetDateTime::now_utc();

        // Backend first.
        let backend_ref = self.backend.put(&cred_id.0.to_string(), &secret).await?;

        let cred = Credential {
            id: cred_id,
            owner_user: owner,
            provider,
            kind,
            label,
            scopes,
            created_at: now,
            last_used_at: None,
            expires_at,
            revoked_at: None,
            revoke_reason: None,
        };

        // Metadata second; compensate on failure.
        if let Err(err) = self
            .store
            .insert_credential(&cred, self.backend.kind(), &backend_ref)
            .await
        {
            // Best-effort compensating backend delete. If this also
            // fails, 3.7's reconciliation handles the orphan
            // (backend entry without metadata is logged as a warning;
            // since we never enumerate the keyring, the orphan stays
            // until manually cleaned).
            if let Err(e) = self.backend.delete(&backend_ref).await {
                tracing::warn!(
                    error = %e,
                    backend_ref = %backend_ref,
                    "failed to compensate backend after metadata insert failure"
                );
            }
            return Err(err);
        }

        // Audit third.
        let payload = audit_proto::CredentialEnrolledPayload {
            credential_id: cred.id.0.to_string(),
            owner_user: cred.owner_user.0.to_string(),
            provider: cred.provider.clone(),
            kind: credential_kind_str(cred.kind).to_string(),
            label: cred.label.clone(),
            backend_kind: self.backend.kind().to_string(),
            authorizing_capability: manage_pass.capability_id().0.to_string(),
            expires_at: cred
                .expires_at
                .and_then(|t| t.format(&Rfc3339).ok())
                .unwrap_or_default(),
        };
        self.audit
            .append(build_event(
                payload,
                Some(owner),
                Some(actor_session),
                None,
                None,
            ))
            .await?;

        Ok(cred)
    }

    async fn rotate(
        &self,
        manage_pass: CapabilityCheckPass,
        id: CredentialId,
        new_secret: Secret,
        actor_session: SessionId,
    ) -> Result<(), CredentialError> {
        validate_pass_authorizes(&self.capabilities, &manage_pass, ManageOrUse::Manage).await?;

        // Acquire the per-credential mutex so we don't race a concurrent
        // `use_handle` that's mid-fetch.
        let lock = self.acquire_lock(id).await;
        let _guard = lock.lock().await;

        let (cred, backend_ref) = self
            .store
            .get_credential(id)
            .await?
            .ok_or(CredentialError::NotFound)?;
        if cred.revoked_at.is_some() {
            return Err(CredentialError::Revoked);
        }
        if backend_ref.kind != self.backend.kind() {
            return Err(CredentialError::InvalidInput(
                "credential backend_kind does not match the configured backend",
            ));
        }

        // Replace the secret bytes under the existing reference. The
        // backend's `put` overwrites; the metadata reference does
        // not change.
        self.backend
            .put(&backend_ref.reference, &new_secret)
            .await?;

        let owner = cred.owner_user;
        let payload = audit_proto::CredentialRotatedPayload {
            credential_id: id.0.to_string(),
            authorizing_capability: manage_pass.capability_id().0.to_string(),
        };
        self.audit
            .append(build_event(
                payload,
                Some(owner),
                Some(actor_session),
                None,
                None,
            ))
            .await?;

        Ok(())
    }

    async fn revoke(
        &self,
        manage_pass: CapabilityCheckPass,
        id: CredentialId,
        reason: String,
        actor_session: SessionId,
    ) -> Result<(), CredentialError> {
        validate_pass_authorizes(&self.capabilities, &manage_pass, ManageOrUse::Manage).await?;

        let lock = self.acquire_lock(id).await;
        {
            let _guard = lock.lock().await;

            let (cred, backend_ref) = self
                .store
                .get_credential(id)
                .await?
                .ok_or(CredentialError::NotFound)?;
            if cred.revoked_at.is_some() {
                // Idempotent: re-revoking a revoked credential is a no-op.
                // The PRD's WHERE-clause guarantee on mark_credential_revoked
                // already covers this; short-circuiting here keeps audit
                // emissions accurate (no duplicate `credential.revoked`
                // entries).
                return Ok(());
            }

            self.store
                .mark_credential_revoked(id, OffsetDateTime::now_utc(), &reason)
                .await?;

            // Best-effort backend delete. NotFound is ignored (already
            // gone). Other errors are logged but not propagated --
            // metadata is the source of truth, and reconciliation will
            // log the orphan on next startup.
            if let Err(e) = self.backend.delete(&backend_ref.reference).await {
                tracing::warn!(
                    error = %e,
                    credential_id = %id.0,
                    "failed to delete backend entry on revoke; metadata is marked revoked"
                );
            }

            let payload = audit_proto::CredentialRevokedPayload {
                credential_id: id.0.to_string(),
                reason: reason.clone(),
                authorizing_capability: manage_pass.capability_id().0.to_string(),
            };
            self.audit
                .append(build_event(
                    payload,
                    Some(cred.owner_user),
                    Some(actor_session),
                    None,
                    None,
                ))
                .await?;
        }
        // Drop the lock guard before sweeping so we can acquire the
        // RwLock write guard without contention.
        drop(lock);
        self.sweep_lock(id).await;
        Ok(())
    }

    async fn get_metadata(&self, id: CredentialId) -> Result<Option<Credential>, CredentialError> {
        Ok(self.store.get_credential(id).await?.map(|(c, _)| c))
    }

    async fn list_for_user(&self, user: UserId) -> Result<Vec<Credential>, CredentialError> {
        self.store.list_credentials_for_user(user).await
    }
}

// =============================================================================
// Helpers
// =============================================================================

#[derive(Clone, Copy)]
enum ManageOrUse {
    Manage,
    #[allow(dead_code)] // Used by 3.6's handle paths.
    Use,
}

/// Validate that the supplied [`CapabilityCheckPass`] authorizes the
/// requested kind of operation. Looks up the underlying capability
/// via the engine and matches its grant.
///
/// The IPC dispatch layer (3.8) will have already run
/// `engine.check(...)` to *produce* the pass — that's where the full
/// `CredentialUse { credential_ids, operations }` matching happens.
/// This function is a defensive guardrail that confirms the pass's
/// capability is at least the right *kind* for the broker call.
async fn validate_pass_authorizes(
    engine: &Arc<dyn CapabilityEngine>,
    pass: &CapabilityCheckPass,
    expected: ManageOrUse,
) -> Result<(), CredentialError> {
    let cap = engine
        .get(pass.capability_id())
        .await
        .map_err(|e| match e {
            solenoid_capabilities::CapabilityError::NotFound => CredentialError::NotAuthorized,
            other => CredentialError::InvalidInput(map_capability_error(other)),
        })?
        .ok_or(CredentialError::NotAuthorized)?;
    let ok = matches!(
        (expected, &cap.grant),
        (ManageOrUse::Manage, CapabilityGrant::CredentialManage)
            | (ManageOrUse::Use, CapabilityGrant::CredentialUse { .. })
    );
    if !ok {
        return Err(CredentialError::NotAuthorized);
    }
    Ok(())
}

fn map_capability_error(_e: solenoid_capabilities::CapabilityError) -> &'static str {
    // The lookup-side errors that can land here are storage / decode
    // errors, none of which the broker should retry. Map to a single
    // static string -- callers see "InvalidInput" with a clear cause.
    "capability lookup failed during broker pass validation"
}
