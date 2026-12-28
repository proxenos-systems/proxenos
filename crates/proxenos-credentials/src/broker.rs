// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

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
use std::time::Duration;

use async_trait::async_trait;
use proxenos_audit::{AuditLog, build_event};
use proxenos_capabilities::{
    CapabilityCheckPass, CapabilityEngine, CapabilityGrant, CheckContext, CredentialOperation,
};
use proxenos_proto::audit as audit_proto;
use proxenos_types::{CredentialId, HandleId, SandboxId, SessionId, TaskId, UserId};
use sqlx::SqlitePool;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::sync::{Mutex, RwLock};
use uuid::Uuid;

use crate::backend::StorageBackend;
use crate::error::CredentialError;
use crate::resolver::ResolveConsumer;
use crate::secret::Secret;
use crate::store::{CredentialStore, credential_kind_str, operation_str};
use crate::{Credential, CredentialHandle, CredentialKind};

/// Subscription OAuth tokens (Claude Pro/Max, `sk-ant-oat*`) are never
/// brokered — Anthropic's consumer terms (clarified 2026-02-19,
/// enforced from 2026-01-09 / 2026-04-04) prohibit their use in any
/// non-official product, and keychain/credential-file
/// extraction-for-reuse is exactly the banned pattern brokering would
/// mechanize (phase-5 design-notes decision 2). The compliant path is
/// the mount-based subscription recipe: the official binary inside the
/// sandbox manages its own OAuth state and Proxenos never touches it.
/// A narrow, documented prefix refusal — applied at `enroll` AND
/// `rotate` (the invariant is the broker never *stores* one; an
/// enroll-only check would let a rotate smuggle one in under an
/// existing id). Removable only with the policy basis re-verified.
const SUBSCRIPTION_TOKEN_PREFIX: &[u8] = b"sk-ant-oat";

/// The refusal message; names the compliant pattern and where it is
/// documented (the `claude-code-subscription` runbook, v1.0/5.5).
const SUBSCRIPTION_TOKEN_REFUSED: &str = "subscription OAuth tokens (sk-ant-oat*) are never brokered; use the mount-based \
     subscription recipe instead (docs/architecture/harness-recipes.md, claude-code-subscription)";

/// Whether `secret` is a subscription OAuth token by prefix. Leading
/// ASCII whitespace is ignored (a pasted token with a stray leading
/// space must not dodge the refusal).
fn is_subscription_token(secret: &Secret) -> bool {
    secret
        .as_bytes()
        .trim_ascii_start()
        .starts_with(SUBSCRIPTION_TOKEN_PREFIX)
}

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

    /// Issue a handle granting use of `credential_id` for the
    /// specified operations to a session or task. The caller has
    /// already verified that `use_pass` authorizes a
    /// `CredentialUse { credential_ids, operations }` grant covering
    /// the requested `credential_id` and `allowed_operations` (the
    /// dispatch arm runs `engine.check` before invoking this).
    ///
    /// Exactly one of `granted_to_task` and `granted_to_session`
    /// must be set; the broker rejects (0, 0) and (1, 1) with
    /// [`CredentialError::InvalidInput`]. The handle's
    /// `expires_at` is `now + ttl`, computed with `checked_add` and
    /// refused as [`CredentialError::InvalidInput`] when the result is out of
    /// range or lands in the past — a `ttl` past `OffsetDateTime`'s year-9999
    /// ceiling would otherwise PANIC, and one whose seconds exceed `i64::MAX`
    /// would wrap negative and mint an already-expired handle. The kernel's
    /// dispatch door range-checks the wire `ttl_seconds` first; this keeps the
    /// broker total for any caller. `use_count_limit = None` means unlimited.
    #[allow(clippy::too_many_arguments)]
    async fn issue_handle(
        &self,
        use_pass: CapabilityCheckPass,
        credential_id: CredentialId,
        granted_to_task: Option<TaskId>,
        granted_to_session: Option<SessionId>,
        allowed_operations: Vec<CredentialOperation>,
        ttl: Duration,
        use_count_limit: Option<u32>,
        actor_session: SessionId,
    ) -> Result<CredentialHandle, CredentialError>;

    /// Fetch a handle's persisted state (including binding,
    /// `authorizing_capability`, `use_count`, expiry, revocation).
    /// Returns `None` if no handle row matches `id`. The dispatch
    /// layer uses this to look up the handle's backing credential
    /// for ownership checks before calling `revoke_handle`.
    async fn get_handle(&self, id: HandleId) -> Result<Option<CredentialHandle>, CredentialError>;

    /// Revoke a handle. Subsequent `use_handle` calls fail with
    /// [`CredentialError::HandleRevoked`]. Idempotent.
    async fn revoke_handle(
        &self,
        id: HandleId,
        reason: String,
        actor_session: SessionId,
    ) -> Result<(), CredentialError>;

    /// Fetch the secret material for `id`, validating handle state,
    /// the post-issuance status of the authorizing capability, and
    /// the handle's binding against `calling_task`. Atomically
    /// increments the use count. Returns the secret on success;
    /// the caller is responsible for using and dropping it
    /// promptly.
    ///
    /// Audits `handle.used` on success; audits `handle.use_denied`
    /// with a reason string on every failure path.
    async fn use_handle(
        &self,
        id: HandleId,
        operation: CredentialOperation,
        calling_task: Option<TaskId>,
    ) -> Result<Secret, CredentialError>;

    /// Same as [`Self::use_handle`] but records `calling_sandbox`
    /// in the audit entry. A sandbox backend calls this after the
    /// guest's handshake, for each credential that it then sends to
    /// the guest over the control channel.
    async fn use_handle_from_sandbox(
        &self,
        id: HandleId,
        operation: CredentialOperation,
        calling_task: Option<TaskId>,
        calling_sandbox: SandboxId,
    ) -> Result<Secret, CredentialError>;

    /// Read the secret bytes for `id` on the daemon's own behalf
    /// (v1.0/phase-5) — the store-egress path behind
    /// [`crate::CredentialResolver`], serving daemon-internal consumers
    /// (the backend probe) that act on operator-bound configuration
    /// rather than through a session or handle.
    ///
    /// AUTHORITY MODEL: there is deliberately no capability pass here.
    /// The capability check happens at *bind* time — attaching a
    /// credential to its consumer is itself capability-gated and
    /// audited (`BackendConfig.credential` rides the
    /// `PoolManage`-gated register RPC) — and every plaintext egress
    /// through this method is audited as `credential.resolved`. This
    /// method is DAEMON-INTERNAL ONLY: it must never be reachable from
    /// IPC dispatch, directly or transitively. v1 is single-owner;
    /// multi-user ownership semantics are a recorded v2 design
    /// question (phase-5 design-notes decision 2).
    ///
    /// Fails with [`CredentialError::NotFound`] /
    /// [`CredentialError::Revoked`] before touching the storage
    /// backend. The audit append is fail-closed: no audit record ⇒ no
    /// plaintext returned.
    async fn resolve_for_daemon(
        &self,
        id: CredentialId,
        consumer: &ResolveConsumer,
    ) -> Result<Secret, CredentialError>;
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

    /// Borrow the storage backend for daemon-startup probes
    /// ("doctor"). The daemon's `main.rs` calls this once before
    /// binding the IPC listener to confirm the backend is
    /// reachable. Production callers MUST NOT use this for
    /// anything other than the synthetic probe -- the broker
    /// methods (enroll/rotate/use_handle) are the supported
    /// access paths and they enforce the per-credential mutex,
    /// audit, etc.
    pub fn backend_for_doctor(&self) -> &dyn StorageBackend {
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
        if let Some(arc) = write.get(&id)
            && Arc::strong_count(arc) == 1
        {
            write.remove(&id);
        }
    }

    /// Walk every active credential, probe the backend for the
    /// matching entry, and mark any orphaned-metadata rows revoked
    /// (with reason `"orphaned: backend entry missing on startup"`).
    /// Each orphan emits a `credential.revoked` audit entry.
    ///
    /// Backend-without-metadata orphans are not detectable from the
    /// metadata side (the `keyring` v3 API does not enumerate),
    /// so we log a warning rather than try to discover them. The
    /// `"proxenos"` service name is unique to this daemon family,
    /// which mitigates the practical risk of cross-app collisions.
    ///
    /// Returns `(orphaned_revoked, probed)`: the count of metadata
    /// rows newly marked revoked plus the total active rows we
    /// probed. Idempotent across restarts: a second call against a
    /// clean database returns `(0, N)`.
    ///
    /// Called by the daemon during startup, after `Broker::doctor()`
    /// confirms the backend is reachable but before the IPC listener
    /// accepts. Daemon `main.rs` wires this in milestone 3.8; for
    /// 3.7b the method ships as a public inherent so the e2e test
    /// can call it directly.
    pub async fn reconcile(&self) -> Result<ReconcileReport, CredentialError> {
        let active = self.store.list_all_active_credentials().await?;
        let mut orphaned: u32 = 0;
        let now = OffsetDateTime::now_utc();
        for (cred, backend_ref) in &active {
            // Skip credentials whose backend_kind doesn't match the
            // configured backend. Production is "keyring"; tests use
            // "memory". A mismatch means the credential was enrolled
            // under a different backend (e.g., daemon swapped configs)
            // -- not an orphan, just unreachable here.
            if backend_ref.kind != self.backend.kind() {
                tracing::warn!(
                    credential_id = %cred.id.0,
                    expected_backend = backend_ref.kind,
                    configured_backend = self.backend.kind(),
                    "skipping reconcile probe: credential's backend_kind does not match"
                );
                continue;
            }
            match self.backend.get(&backend_ref.reference).await {
                Ok(_secret) => {
                    // Backend has the entry. Drop the secret immediately
                    // -- we never wanted it; we just wanted to confirm
                    // the entry exists.
                }
                Err(crate::error::BackendError::NotFound) => {
                    // Orphan: metadata says the credential is active,
                    // but the backend has no matching entry.
                    let reason = "orphaned: backend entry missing on startup";
                    self.store
                        .mark_credential_revoked(cred.id, now, reason)
                        .await?;
                    let payload = audit_proto::CredentialRevokedPayload {
                        credential_id: cred.id.0.to_string(),
                        reason: reason.to_string(),
                        // System-driven revocation -- no authorizing
                        // capability.
                        authorizing_capability: String::new(),
                    };
                    self.audit
                        .append(build_event(
                            payload,
                            Some(cred.owner_user),
                            None,
                            None,
                            None,
                        ))
                        .await?;
                    orphaned += 1;
                    tracing::warn!(
                        credential_id = %cred.id.0,
                        owner = %cred.owner_user.0,
                        provider = cred.provider,
                        label = cred.label,
                        "marked credential revoked: backend entry missing on startup"
                    );
                }
                Err(other) => {
                    // Backend errored for some other reason
                    // (Unavailable, PermissionDenied). Don't mark the
                    // credential revoked -- the backend may simply be
                    // locked. Log and continue.
                    tracing::warn!(
                        credential_id = %cred.id.0,
                        error = %other,
                        "reconcile probe errored; leaving credential as-is"
                    );
                }
            }
        }
        Ok(ReconcileReport {
            probed: active.len() as u32,
            orphaned_revoked: orphaned,
        })
    }
}

/// Result of [`BrokerImpl::reconcile`]. Used by daemon-startup
/// logging (3.8) and the e2e test (3.9).
#[derive(Debug, Clone, Copy)]
pub struct ReconcileReport {
    /// Total number of active credentials that were probed.
    pub probed: u32,
    /// Number of credentials newly marked revoked because the
    /// backend was missing the matching entry.
    pub orphaned_revoked: u32,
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
        if is_subscription_token(&secret) {
            return Err(CredentialError::InvalidInput(SUBSCRIPTION_TOKEN_REFUSED));
        }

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
        if is_subscription_token(&new_secret) {
            return Err(CredentialError::InvalidInput(SUBSCRIPTION_TOKEN_REFUSED));
        }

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

    async fn issue_handle(
        &self,
        use_pass: CapabilityCheckPass,
        credential_id: CredentialId,
        granted_to_task: Option<TaskId>,
        granted_to_session: Option<SessionId>,
        allowed_operations: Vec<CredentialOperation>,
        ttl: Duration,
        use_count_limit: Option<u32>,
        actor_session: SessionId,
    ) -> Result<CredentialHandle, CredentialError> {
        validate_pass_authorizes(&self.capabilities, &use_pass, ManageOrUse::Use).await?;

        // Confirm the credential exists, isn't revoked, and that the
        // pass actually covers the requested credential + operations.
        let cap = self
            .capabilities
            .get(use_pass.capability_id())
            .await
            .map_err(|_| CredentialError::NotAuthorized)?
            .ok_or(CredentialError::NotAuthorized)?;
        // The capability can be revoked after the check that made this pass (a
        // session that closes mid-launch, say): mint no handle from it. A
        // revoke that lands between this read and the insert below still
        // leaves a handle row, unusable because `use_handle` re-validates the
        // capability on every call (owed/release-readiness/t13/19).
        if cap.revoked_at.is_some() {
            return Err(CredentialError::NotAuthorized);
        }
        // Or it can have expired since, judged as the engine's `check` does.
        if let Some(exp) = cap.expires_at
            && exp <= OffsetDateTime::now_utc()
        {
            return Err(CredentialError::NotAuthorized);
        }
        if !pass_covers_credential_and_ops(&cap.grant, credential_id, &allowed_operations) {
            return Err(CredentialError::NotAuthorized);
        }

        let (cred, _backend_ref) = self
            .store
            .get_credential(credential_id)
            .await?
            .ok_or(CredentialError::NotFound)?;
        if cred.revoked_at.is_some() {
            return Err(CredentialError::Revoked);
        }

        let now = OffsetDateTime::now_utc();
        // CHECKED, not `+`. `impl Add<Duration> for OffsetDateTime` is
        // `checked_add(..).expect("resulting value is out of range")` — a panic
        // in whatever task called us — and `ttl.as_secs() as i64` is lossy:
        // `ttl_seconds` is a wire `uint64`, so anything at or above 2^63 wraps
        // NEGATIVE and mints a handle that is already expired instead of
        // refusing it. Defense in depth: the dispatch door range-checks first
        // (a `bad_request` for the caller), and this makes the broker itself
        // total for any caller.
        let expires_at = now
            .checked_add(time::Duration::seconds(ttl.as_secs() as i64))
            .and_then(|t| t.checked_add(time::Duration::nanoseconds(i64::from(ttl.subsec_nanos()))))
            // The lossy-cast arm: a wrapped-negative TTL lands in the past, and
            // an already-expired handle must be a refusal, not a mint.
            .filter(|t| *t >= now)
            .ok_or(CredentialError::InvalidInput(
                "ttl_seconds is out of range for a handle expiry",
            ))?;

        let handle = CredentialHandle {
            id: HandleId(Uuid::new_v4()),
            credential_id,
            authorizing_capability: use_pass.capability_id(),
            granted_to_session,
            granted_to_task,
            granted_by_session: actor_session,
            allowed_operations: allowed_operations.clone(),
            use_count_limit,
            use_count: 0,
            granted_at: now,
            expires_at,
            revoked_at: None,
            revoke_reason: None,
        };
        // The store enforces "exactly one of session/task" at the
        // CHECK constraint and the API boundary; surface the
        // canonical error here.
        self.store.insert_handle(&handle).await?;

        let payload = audit_proto::HandleIssuedPayload {
            handle_id: handle.id.0.to_string(),
            credential_id: credential_id.0.to_string(),
            authorizing_capability: use_pass.capability_id().0.to_string(),
            granted_to_session: granted_to_session
                .map(|s| s.0.to_string())
                .unwrap_or_default(),
            granted_to_task: granted_to_task.map(|t| t.0.to_string()).unwrap_or_default(),
            allowed_operations: allowed_operations.iter().map(operation_str).collect(),
            expires_at: expires_at.format(&Rfc3339).unwrap_or_default(),
            use_count_limit: use_count_limit.unwrap_or(0),
        };
        self.audit
            .append(build_event(
                payload,
                Some(cred.owner_user),
                Some(actor_session),
                granted_to_task,
                None,
            ))
            .await?;

        Ok(handle)
    }

    async fn get_handle(&self, id: HandleId) -> Result<Option<CredentialHandle>, CredentialError> {
        self.store.get_handle(id).await
    }

    async fn revoke_handle(
        &self,
        id: HandleId,
        reason: String,
        actor_session: SessionId,
    ) -> Result<(), CredentialError> {
        let existing = self
            .store
            .get_handle(id)
            .await?
            .ok_or(CredentialError::HandleNotFound)?;
        if existing.revoked_at.is_some() {
            // Idempotent — short-circuit so we don't append a duplicate
            // `handle.revoked` audit entry.
            return Ok(());
        }
        self.store
            .mark_handle_revoked(id, OffsetDateTime::now_utc(), &reason)
            .await?;
        let payload = audit_proto::HandleRevokedPayload {
            handle_id: id.0.to_string(),
            reason,
        };
        self.audit
            .append(build_event(
                payload,
                None,
                Some(actor_session),
                existing.granted_to_task,
                None,
            ))
            .await?;
        Ok(())
    }

    async fn use_handle(
        &self,
        id: HandleId,
        operation: CredentialOperation,
        calling_task: Option<TaskId>,
    ) -> Result<Secret, CredentialError> {
        self.use_handle_internal(id, operation, calling_task, None)
            .await
    }

    async fn use_handle_from_sandbox(
        &self,
        id: HandleId,
        operation: CredentialOperation,
        calling_task: Option<TaskId>,
        calling_sandbox: SandboxId,
    ) -> Result<Secret, CredentialError> {
        self.use_handle_internal(id, operation, calling_task, Some(calling_sandbox))
            .await
    }

    async fn resolve_for_daemon(
        &self,
        id: CredentialId,
        consumer: &ResolveConsumer,
    ) -> Result<Secret, CredentialError> {
        // 1. Metadata; refuse missing/revoked before any backend touch.
        let (cred, backend_ref) = self
            .store
            .get_credential(id)
            .await?
            .ok_or(CredentialError::NotFound)?;
        if cred.revoked_at.is_some() {
            return Err(CredentialError::Revoked);
        }

        // 2. Backend read under the per-credential mutex (serializes
        // against a concurrent rotate mid-put; mirrors use_handle
        // steps 6–8).
        let secret = {
            let lock = self.acquire_lock(id).await;
            let _guard = lock.lock().await;
            self.backend.get(&backend_ref.reference).await?
        };

        // 3. Audit the store egress — fail-closed: if the append
        // fails, `secret` drops (zeroized) and is never returned.
        // Kernel-attributed (no session — the daemon acts as itself
        // on operator-bound configuration); actor_user carries the
        // credential's owner.
        let payload = audit_proto::CredentialResolvedPayload {
            credential_id: id.0.to_string(),
            consumer: consumer.consumer_str().to_string(),
            context: consumer.context().unwrap_or_default(),
        };
        self.audit
            .append(build_event(
                payload,
                Some(cred.owner_user),
                None,
                None,
                None,
            ))
            .await?;

        // 4. Best-effort last_used_at (mirrors use_handle; the audit
        // entry is the canonical usage record).
        let now = OffsetDateTime::now_utc();
        if let Err(e) = self.store.update_last_used(id, now).await {
            tracing::warn!(error = %e, "failed to update last_used_at");
        }

        Ok(secret)
    }
}

impl BrokerImpl {
    /// Shared implementation for `use_handle` /
    /// `use_handle_from_sandbox`. The only difference between the
    /// two paths is the audit event's `calling_sandbox` field.
    ///
    /// Validation order (each failure emits `handle.use_denied` with
    /// a reason string before returning):
    /// 1. Load handle (`HandleNotFound` -> reason "not_found")
    /// 2. Validate binding (`HandleBindingMismatch` -> "binding_mismatch")
    /// 3. Validate operation in allowed set (`OperationNotPermitted`
    ///    -> "operation_not_permitted")
    /// 4. Re-validate authorizing capability via `engine.check`
    ///    (`AuthorizingCapabilityInvalid` -> "authorizing_capability_invalid")
    /// 5. Atomic increment use_count; on failure, distinguish
    ///    `HandleRevoked` / `HandleExpired` /
    ///    `HandleUseLimitExceeded` by re-loading the row (reasons
    ///    "revoked" / "expired" / "use_limit_exceeded")
    /// 6. Acquire per-credential mutex (serializes against rotate)
    /// 7. Re-fetch credential metadata; reject if revoked
    ///    (`Revoked` -> "credential_revoked")
    /// 8. Backend `get` for the secret bytes
    /// 9. Best-effort `update_last_used`
    /// 10. Audit `handle.used`
    async fn use_handle_internal(
        &self,
        id: HandleId,
        operation: CredentialOperation,
        calling_task: Option<TaskId>,
        calling_sandbox: Option<SandboxId>,
    ) -> Result<Secret, CredentialError> {
        let result = self
            .use_handle_inner(id, &operation, calling_task, calling_sandbox)
            .await;
        match &result {
            Ok((_secret, cred_id)) => {
                let payload = audit_proto::HandleUsedPayload {
                    handle_id: id.0.to_string(),
                    credential_id: cred_id.0.to_string(),
                    operation: operation_str(&operation),
                    calling_sandbox: calling_sandbox.map(|s| s.0.to_string()).unwrap_or_default(),
                    calling_task: calling_task.map(|t| t.0.to_string()).unwrap_or_default(),
                };
                if let Err(e) = self
                    .audit
                    .append(build_event(
                        payload,
                        None,
                        None,
                        calling_task,
                        calling_sandbox,
                    ))
                    .await
                {
                    tracing::warn!(error = %e, "failed to audit handle.used");
                }
            }
            Err(err) => {
                let reason = use_denied_reason(err).to_string();
                let payload = audit_proto::HandleUseDeniedPayload {
                    handle_id: id.0.to_string(),
                    reason,
                    calling_sandbox: calling_sandbox.map(|s| s.0.to_string()).unwrap_or_default(),
                    calling_task: calling_task.map(|t| t.0.to_string()).unwrap_or_default(),
                };
                if let Err(e) = self
                    .audit
                    .append(build_event(
                        payload,
                        None,
                        None,
                        calling_task,
                        calling_sandbox,
                    ))
                    .await
                {
                    tracing::warn!(error = %e, "failed to audit handle.use_denied");
                }
            }
        }
        result.map(|(secret, _)| secret)
    }

    /// Inner validation + fetch. Returns `(Secret, CredentialId)`
    /// on success so the audit emit knows the credential id; on
    /// error, the caller's audit emit only needs the handle id and
    /// reason (both available from the function's inputs).
    async fn use_handle_inner(
        &self,
        id: HandleId,
        operation: &CredentialOperation,
        calling_task: Option<TaskId>,
        calling_sandbox: Option<SandboxId>,
    ) -> Result<(Secret, CredentialId), CredentialError> {
        // 1. Load handle.
        let handle = self
            .store
            .get_handle(id)
            .await?
            .ok_or(CredentialError::HandleNotFound)?;

        // 2. Validate binding. Task-bound handles require
        // `calling_task` to match; session-bound handles tolerate
        // either a session call (calling_task == None) or a
        // task-of-that-session call (calling_task == Some(_) is
        // OK because session scope is broader). The PRD's v1
        // semantics treat session-bound as "any task in this
        // session is fine", so we only enforce match for
        // task-bound.
        if let Some(bound_task) = handle.granted_to_task
            && calling_task != Some(bound_task)
        {
            return Err(CredentialError::HandleBindingMismatch {
                bound: Some(bound_task),
                caller: calling_task,
            });
        }

        // 3. Validate operation.
        if !handle.allowed_operations.iter().any(|op| op == operation) {
            return Err(CredentialError::OperationNotPermitted(operation.clone()));
        }

        // 4. Re-validate authorizing capability. The engine.check
        // call audits `capability.checked` (or `capability.denied`)
        // for forensic completeness; on failure we map any
        // CapabilityError to AuthorizingCapabilityInvalid because
        // every category (NotFound, Revoked, Expired, GrantExceeded,
        // BindingMismatch) is observationally a "this cap can no
        // longer authorize this handle".
        let required = CapabilityGrant::CredentialUse {
            credential_ids: vec![handle.credential_id],
            operations: vec![operation.clone()],
        };
        let ctx = CheckContext {
            calling_task,
            calling_session: Some(handle.granted_by_session),
            calling_sandbox,
            operation_summary: format!("use_handle: {}", operation_str(operation)),
        };
        if self
            .capabilities
            .check(handle.authorizing_capability, &required, ctx)
            .await
            .is_err()
        {
            return Err(CredentialError::AuthorizingCapabilityInvalid);
        }

        // 5. Atomic increment use_count. The store's conditional
        // UPDATE encodes "not revoked AND not expired AND under
        // limit" in a single round trip.
        let now = OffsetDateTime::now_utc();
        let incremented = self.store.increment_handle_use_count(id, now).await?;
        if !incremented {
            // Distinguish the cause for the typed error. We re-load
            // the row because three states (revoked / expired /
            // limit) all surface as "increment did not affect any
            // row". The re-load is racy with concurrent revocations,
            // but the worst case is a slightly less specific error
            // — never an over-increment, which is the load-bearing
            // property the WHERE clause defends.
            let h = self
                .store
                .get_handle(id)
                .await?
                .ok_or(CredentialError::HandleNotFound)?;
            return Err(if h.revoked_at.is_some() {
                CredentialError::HandleRevoked
            } else if h.expires_at <= now {
                CredentialError::HandleExpired
            } else {
                CredentialError::HandleUseLimitExceeded
            });
        }

        // 6. Acquire per-credential mutex (serializes vs rotate).
        let lock = self.acquire_lock(handle.credential_id).await;
        let _guard = lock.lock().await;

        // 7. Re-fetch credential. May have been revoked between
        // the engine.check and now; the per-credential mutex
        // ensures rotate isn't mid-flight, but a separate revoke
        // call may have committed.
        let (cred, backend_ref) = self
            .store
            .get_credential(handle.credential_id)
            .await?
            .ok_or(CredentialError::NotFound)?;
        if cred.revoked_at.is_some() {
            return Err(CredentialError::Revoked);
        }

        // 8. Fetch from backend.
        let secret = self.backend.get(&backend_ref.reference).await?;

        // 9. Best-effort last_used_at update. Not load-bearing; if
        // it fails the secret is still returned (the audit entry
        // is the canonical record of usage).
        if let Err(e) = self.store.update_last_used(handle.credential_id, now).await {
            tracing::warn!(error = %e, "failed to update last_used_at");
        }

        Ok((secret, handle.credential_id))
    }
}

// =============================================================================
// Helpers
// =============================================================================

/// Map a CredentialError to the reason string used in
/// `HandleUseDeniedPayload.reason`. Reason strings are append-only
/// per CLAUDE.md normative invariants.
fn use_denied_reason(err: &CredentialError) -> &'static str {
    match err {
        CredentialError::HandleNotFound => "not_found",
        CredentialError::HandleExpired => "expired",
        CredentialError::HandleRevoked => "revoked",
        CredentialError::HandleUseLimitExceeded => "use_limit_exceeded",
        CredentialError::HandleBindingMismatch { .. } => "binding_mismatch",
        CredentialError::OperationNotPermitted(_) => "operation_not_permitted",
        CredentialError::AuthorizingCapabilityInvalid => "authorizing_capability_invalid",
        CredentialError::Revoked => "credential_revoked",
        CredentialError::NotFound => "credential_not_found",
        CredentialError::DuplicateLabel
        | CredentialError::NotAuthorized
        | CredentialError::InvalidInput(_)
        | CredentialError::Backend(_)
        | CredentialError::AuditWrite(_)
        | CredentialError::Storage(_) => "internal",
    }
}

/// Confirm that the supplied capability's grant covers the
/// requested credential and operations. Used by `issue_handle` as
/// a defensive check on top of `validate_pass_authorizes`'s
/// kind-only check.
fn pass_covers_credential_and_ops(
    grant: &CapabilityGrant,
    credential_id: CredentialId,
    operations: &[CredentialOperation],
) -> bool {
    match grant {
        CapabilityGrant::CredentialUse {
            credential_ids,
            operations: cap_ops,
        } => {
            credential_ids.contains(&credential_id)
                && operations.iter().all(|op| cap_ops.iter().any(|c| c == op))
        }
        _ => false,
    }
}

#[derive(Clone, Copy)]
enum ManageOrUse {
    Manage,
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
            proxenos_capabilities::CapabilityError::NotFound => CredentialError::NotAuthorized,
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

fn map_capability_error(_e: proxenos_capabilities::CapabilityError) -> &'static str {
    // The lookup-side errors that can land here are storage / decode
    // errors, none of which the broker should retry. Map to a single
    // static string -- callers see "InvalidInput" with a clear cause.
    "capability lookup failed during broker pass validation"
}

// `acquire_lock`/`sweep_lock` are `pub(crate)` (invisible to the
// integration test binary, a separate crate); `use_denied_reason` and
// `map_capability_error` are fully private. All four need a direct
// in-src test — the only legal destination for a private-fn-only
// survivor.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::MemoryBackend;
    use proxenos_audit::SqliteAuditLog;
    use proxenos_capabilities::CapabilityEngineImpl;

    async fn test_broker() -> (tempfile::TempDir, proxenos_store::Store, BrokerImpl) {
        let tmp = tempfile::TempDir::new().unwrap();
        let store = proxenos_store::Store::open(tmp.path()).await.unwrap();
        let pool = store.pool().clone();
        let audit =
            Arc::new(SqliteAuditLog::open(pool.clone()).await.unwrap()) as Arc<dyn AuditLog>;
        let engine: Arc<dyn CapabilityEngine> =
            Arc::new(CapabilityEngineImpl::new(pool.clone(), Arc::clone(&audit)));
        let backend: Box<dyn StorageBackend> = Box::new(MemoryBackend::new());
        let broker = BrokerImpl::new(pool, backend, engine, audit);
        (tmp, store, broker)
    }

    #[tokio::test]
    async fn acquire_lock_returns_the_same_arc_for_the_same_id() {
        let (_tmp, _store, broker) = test_broker().await;
        let id = CredentialId(Uuid::new_v4());
        let a = broker.acquire_lock(id).await;
        let b = broker.acquire_lock(id).await;
        assert!(
            Arc::ptr_eq(&a, &b),
            "acquire_lock must return the SAME mutex for repeated calls \
             with the same id, not a fresh one each time"
        );
    }

    #[tokio::test]
    async fn sweep_lock_removes_an_uncontended_entry() {
        let (_tmp, _store, broker) = test_broker().await;
        let id = CredentialId(Uuid::new_v4());
        let a = broker.acquire_lock(id).await;
        // A raw-pointer comparison after drop is unreliable: the allocator
        // can (and does, for this tiny Mutex<()>) reuse the freed address
        // for the next allocation, making a fresh Arc compare equal to the
        // dropped one by pure coincidence. `Weak` tracks the actual
        // refcount bookkeeping instead, so `upgrade()` correctly reports
        // "gone" regardless of address reuse.
        let weak = Arc::downgrade(&a);
        drop(a); // only the map's own clone remains: strong_count == 1
        broker.sweep_lock(id).await;
        assert!(
            weak.upgrade().is_none(),
            "an uncontended entry (strong_count == 1) must be swept, \
             dropping the map's last strong reference"
        );
    }

    #[tokio::test]
    async fn sweep_lock_leaves_a_contended_entry_alone() {
        let (_tmp, _store, broker) = test_broker().await;
        let id = CredentialId(Uuid::new_v4());
        let held = broker.acquire_lock(id).await; // kept alive: strong_count > 1
        broker.sweep_lock(id).await;
        let b = broker.acquire_lock(id).await;
        assert!(
            Arc::ptr_eq(&held, &b),
            "a still-held entry (strong_count > 1) must survive sweep_lock"
        );
    }

    #[test]
    fn use_denied_reason_maps_every_variant() {
        use proxenos_capabilities::CredentialOperation;
        let cases: &[(CredentialError, &str)] = &[
            (CredentialError::HandleNotFound, "not_found"),
            (CredentialError::HandleExpired, "expired"),
            (CredentialError::HandleRevoked, "revoked"),
            (
                CredentialError::HandleUseLimitExceeded,
                "use_limit_exceeded",
            ),
            (
                CredentialError::HandleBindingMismatch {
                    bound: None,
                    caller: None,
                },
                "binding_mismatch",
            ),
            (
                CredentialError::OperationNotPermitted(CredentialOperation::Generic),
                "operation_not_permitted",
            ),
            (
                CredentialError::AuthorizingCapabilityInvalid,
                "authorizing_capability_invalid",
            ),
            (CredentialError::Revoked, "credential_revoked"),
            (CredentialError::NotFound, "credential_not_found"),
            (CredentialError::InvalidInput("x"), "internal"),
        ];
        for (err, expected) in cases {
            assert_eq!(use_denied_reason(err), *expected, "{err:?}");
        }
    }

    #[test]
    fn map_capability_error_names_the_failure() {
        let msg = map_capability_error(proxenos_capabilities::CapabilityError::Storage(
            sqlx::Error::PoolClosed,
        ));
        assert_eq!(
            msg,
            "capability lookup failed during broker pass validation"
        );
    }
}
