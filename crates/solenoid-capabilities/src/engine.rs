//! [`CapabilityEngine`] — the trait-and-impl that ties [`CapabilityStore`]
//! to the audit log and enforces the capability lattice.
//!
//! Every lifecycle operation (issue, attenuate, revoke) emits a typed
//! audit event; every successful check emits one too, and every failed
//! check emits a `capability.denied` entry before returning the error
//! to the caller. The only constructor of [`CapabilityCheckPass`] lives
//! in this module's `check` method (via the `pub(crate)` constructor on
//! the token), making "forgetting to check" structurally impossible at
//! call sites.

use crate::codec::{binding_kind_str, encode_grant, grant_kind_str};
use crate::error::CapabilityError;
use crate::grant::{Attenuable, CapabilityGrant};
use crate::pass::CapabilityCheckPass;
use crate::seed::SEED_PHASE;
use crate::store::CapabilityStore;
use crate::{BindingKind, Capability, CapabilityBinding, CapabilityTemplate, CheckContext};
use async_trait::async_trait;
use solenoid_audit::{AuditLog, build_event};
use solenoid_proto::audit as audit_proto;
use solenoid_types::{CapabilityId, CapabilityTemplateId, SessionId, TaskId, UserId};
use sqlx::SqlitePool;
use std::sync::Arc;
use time::OffsetDateTime;
use uuid::Uuid;

/// The capability engine. Composed from a [`CapabilityStore`] + an
/// [`AuditLog`]; held by `solenoid-kernel` from milestone 2.6 onward.
#[async_trait]
pub trait CapabilityEngine: Send + Sync {
    /// Issue a new root capability. Used for template instantiation
    /// and direct user-level grants. Emits `capability.issued`.
    async fn issue(
        &self,
        grant: CapabilityGrant,
        binding: CapabilityBinding,
        owner: UserId,
        issued_by: SessionId,
        expires_at: Option<OffsetDateTime>,
        label: String,
    ) -> Result<Capability, CapabilityError>;

    /// Instantiate a template into a concrete capability. Emits
    /// `capability.issued`.
    async fn issue_from_template(
        &self,
        template_id: CapabilityTemplateId,
        binding: CapabilityBinding,
        owner: UserId,
        issued_by: SessionId,
    ) -> Result<Capability, CapabilityError>;

    /// Derive a child capability from a parent. The child grant must
    /// be `is_at_most_as_permissive_as` the parent's grant. Emits
    /// `capability.attenuated`.
    async fn attenuate(
        &self,
        parent_id: CapabilityId,
        child_grant: CapabilityGrant,
        binding: CapabilityBinding,
        issued_by: SessionId,
        expires_at: Option<OffsetDateTime>,
        label: String,
    ) -> Result<Capability, CapabilityError>;

    /// Revoke a capability and every descendant via `parent_id`.
    /// Emits one `capability.revoked` per newly-revoked row; the
    /// root's payload carries `cascade_count = N` (newly-revoked
    /// total), descendants carry `cascade_count = 0`. Returns N.
    async fn revoke(
        &self,
        id: CapabilityId,
        reason: String,
        actor_session: SessionId,
    ) -> Result<u32, CapabilityError>;

    /// Check whether the capability authorizes `required` from the
    /// given context. On success, emits `capability.checked` and
    /// returns a [`CapabilityCheckPass`]. On any failure, emits
    /// `capability.denied` and returns the typed error.
    async fn check(
        &self,
        id: CapabilityId,
        required: &CapabilityGrant,
        context: CheckContext,
    ) -> Result<CapabilityCheckPass, CapabilityError>;

    /// Fetch a capability by id, or `None` if it does not exist.
    async fn get(&self, id: CapabilityId) -> Result<Option<Capability>, CapabilityError>;

    /// All capabilities currently bound to `session` (revoked rows
    /// included; consumers filter as needed).
    async fn list_for_session(
        &self,
        session: SessionId,
    ) -> Result<Vec<Capability>, CapabilityError>;

    /// All capabilities currently bound to `task`.
    async fn list_for_task(&self, task: TaskId) -> Result<Vec<Capability>, CapabilityError>;

    /// All capabilities owned by `user` (any binding).
    async fn list_for_user(&self, user: UserId) -> Result<Vec<Capability>, CapabilityError>;
}

/// Default implementation of [`CapabilityEngine`].
pub struct CapabilityEngineImpl {
    store: CapabilityStore,
    audit: Arc<dyn AuditLog>,
}

impl CapabilityEngineImpl {
    /// Construct the engine over an existing pool and audit log.
    pub fn new(pool: SqlitePool, audit: Arc<dyn AuditLog>) -> Self {
        Self {
            store: CapabilityStore::new(pool),
            audit,
        }
    }

    /// Idempotently seed `templates` into `capability_templates`.
    ///
    /// For each candidate, looks up existing rows for the same
    /// `(role_id, binding_kind)` and skips the candidate when an
    /// existing row matches both `grant_kind` and the encoded
    /// `grant_payload` byte-for-byte. Otherwise inserts the
    /// candidate row.
    ///
    /// Returns the number of newly-inserted rows. A second call
    /// against the same database is a no-op (returns 0).
    ///
    /// Future-phase template rows in the database (those introduced
    /// by a newer daemon writing into the same DB) are never deleted
    /// or updated — they only contribute to the "match? skip"
    /// decision when their content collides with a Phase 2
    /// candidate, which by construction will not happen.
    pub async fn seed_default_templates(
        &self,
        templates: Vec<CapabilityTemplate>,
    ) -> Result<u32, CapabilityError> {
        let now = OffsetDateTime::now_utc();
        let mut inserted: u32 = 0;
        for candidate in templates {
            let existing = self
                .store
                .list_templates_for_role_binding(&candidate.role_id, candidate.binding_kind)
                .await?;
            let candidate_kind = grant_kind_str(&candidate.grant);
            let candidate_payload = encode_grant(&candidate.grant);
            let collides = existing.iter().any(|t| {
                grant_kind_str(&t.grant) == candidate_kind
                    && encode_grant(&t.grant) == candidate_payload
            });
            if collides {
                continue;
            }
            self.store
                .insert_template(&candidate, SEED_PHASE, now)
                .await?;
            inserted += 1;
        }
        Ok(inserted)
    }
}

#[async_trait]
impl CapabilityEngine for CapabilityEngineImpl {
    async fn issue(
        &self,
        grant: CapabilityGrant,
        binding: CapabilityBinding,
        owner: UserId,
        issued_by: SessionId,
        expires_at: Option<OffsetDateTime>,
        label: String,
    ) -> Result<Capability, CapabilityError> {
        let cap = build_capability(grant, None, binding, owner, issued_by, expires_at, label)?;
        self.store.insert_capability(&cap).await?;
        self.emit_issued(&cap).await?;
        Ok(cap)
    }

    async fn issue_from_template(
        &self,
        template_id: CapabilityTemplateId,
        binding: CapabilityBinding,
        owner: UserId,
        issued_by: SessionId,
    ) -> Result<Capability, CapabilityError> {
        let template = self
            .store
            .get_template(template_id)
            .await?
            .ok_or(CapabilityError::TemplateNotFound)?;
        if !binding_matches_template_kind(&binding, template.binding_kind) {
            return Err(CapabilityError::InvalidBinding(
                "binding kind does not match template binding kind",
            ));
        }
        let label = format!("{}{}", template.label_prefix, label_uniquifier(&binding));
        let cap = build_capability(
            template.grant,
            None,
            binding,
            owner,
            issued_by,
            /* expires_at */ None,
            label,
        )?;
        self.store.insert_capability(&cap).await?;
        self.emit_issued(&cap).await?;
        Ok(cap)
    }

    async fn attenuate(
        &self,
        parent_id: CapabilityId,
        child_grant: CapabilityGrant,
        binding: CapabilityBinding,
        issued_by: SessionId,
        expires_at: Option<OffsetDateTime>,
        label: String,
    ) -> Result<Capability, CapabilityError> {
        let parent = self
            .store
            .get_capability(parent_id)
            .await?
            .ok_or(CapabilityError::NotFound)?;
        if parent.revoked_at.is_some() {
            return Err(CapabilityError::Revoked);
        }
        if let Some(exp) = parent.expires_at {
            if exp <= OffsetDateTime::now_utc() {
                return Err(CapabilityError::Expired);
            }
        }
        if !child_grant.is_at_most_as_permissive_as(&parent.grant) {
            return Err(CapabilityError::AttenuationOverreach);
        }
        let cap = build_capability(
            child_grant,
            Some(parent_id),
            binding,
            parent.owner_user,
            issued_by,
            expires_at,
            label,
        )?;
        self.store.insert_capability(&cap).await?;
        self.emit_attenuated(&cap).await?;
        Ok(cap)
    }

    async fn revoke(
        &self,
        id: CapabilityId,
        reason: String,
        _actor_session: SessionId,
    ) -> Result<u32, CapabilityError> {
        // Confirm the capability exists; the cascade helper would also
        // return NotFound for a missing root, but a pre-check makes the
        // error path explicit.
        if self.store.get_capability(id).await?.is_none() {
            return Err(CapabilityError::NotFound);
        }
        let now = OffsetDateTime::now_utc();
        let revoked = self
            .store
            .mark_descendants_revoked(id, now, &reason)
            .await?;
        let cascade_count = revoked.len() as u32;
        for (idx, revoked_id) in revoked.iter().enumerate() {
            let payload = audit_proto::CapabilityRevokedPayload {
                capability_id: revoked_id.0.to_string(),
                reason: reason.clone(),
                cascade_count: if idx == 0 { cascade_count } else { 0 },
            };
            // No explicit user/session attribution for the audit row's
            // own actor fields here — ownership is the IPC handler's
            // job; the engine just records the revocation. Phase 2
            // could wire actor_user via a fetch, but the payload's
            // capability_id already identifies the owner via the row.
            self.audit
                .append(build_event(payload, None, None, None, None))
                .await?;
        }
        Ok(cascade_count)
    }

    async fn check(
        &self,
        id: CapabilityId,
        required: &CapabilityGrant,
        context: CheckContext,
    ) -> Result<CapabilityCheckPass, CapabilityError> {
        let required_kind = grant_kind_str(required).to_string();

        let cap = match self.store.get_capability(id).await? {
            Some(c) => c,
            None => {
                self.emit_denied(id, &required_kind, "not_found", &context, false)
                    .await?;
                return Err(CapabilityError::NotFound);
            }
        };

        if cap.revoked_at.is_some() {
            self.emit_denied(id, &required_kind, "revoked", &context, true)
                .await?;
            return Err(CapabilityError::Revoked);
        }
        if let Some(exp) = cap.expires_at {
            if exp <= OffsetDateTime::now_utc() {
                self.emit_denied(id, &required_kind, "expired", &context, true)
                    .await?;
                return Err(CapabilityError::Expired);
            }
        }
        if let Err(reason) = check_binding(&cap, &context) {
            self.emit_denied(id, &required_kind, reason, &context, true)
                .await?;
            return Err(CapabilityError::BindingMismatch);
        }
        if !required.is_at_most_as_permissive_as(&cap.grant) {
            self.emit_denied(id, &required_kind, "grant_exceeded", &context, true)
                .await?;
            return Err(CapabilityError::GrantExceeded);
        }

        let payload = audit_proto::CapabilityCheckedPayload {
            capability_id: id.0.to_string(),
            required_grant_kind: required_kind,
            calling_task: context
                .calling_task
                .map(|t| t.0.to_string())
                .unwrap_or_default(),
            calling_session: context.calling_session.0.to_string(),
            calling_sandbox: context
                .calling_sandbox
                .map(|s| s.0.to_string())
                .unwrap_or_default(),
            operation_summary: context.operation_summary.clone(),
        };
        let entry = self
            .audit
            .append(build_event(
                payload,
                Some(cap.owner_user),
                Some(context.calling_session),
                context.calling_task,
                context.calling_sandbox,
            ))
            .await?;
        Ok(CapabilityCheckPass::new(
            id,
            entry.timestamp,
            entry.sequence,
        ))
    }

    async fn get(&self, id: CapabilityId) -> Result<Option<Capability>, CapabilityError> {
        self.store.get_capability(id).await
    }

    async fn list_for_session(
        &self,
        session: SessionId,
    ) -> Result<Vec<Capability>, CapabilityError> {
        self.store.list_by_session(session).await
    }

    async fn list_for_task(&self, task: TaskId) -> Result<Vec<Capability>, CapabilityError> {
        self.store.list_by_task(task).await
    }

    async fn list_for_user(&self, user: UserId) -> Result<Vec<Capability>, CapabilityError> {
        self.store.list_by_user(user).await
    }
}

// =============================================================================
// Audit emission helpers
// =============================================================================

impl CapabilityEngineImpl {
    async fn emit_issued(&self, cap: &Capability) -> Result<(), CapabilityError> {
        let binding = binding_label(cap);
        let payload = audit_proto::CapabilityIssuedPayload {
            capability_id: cap.id.0.to_string(),
            grant_kind: grant_kind_str(&cap.grant).to_string(),
            binding,
            parent_id: cap.parent_id.map(|p| p.0.to_string()).unwrap_or_default(),
            owner_user: cap.owner_user.0.to_string(),
            label: cap.label.clone(),
            expires_at: cap
                .expires_at
                .and_then(|t| {
                    t.format(&time::format_description::well_known::Rfc3339)
                        .ok()
                })
                .unwrap_or_default(),
        };
        self.audit
            .append(build_event(
                payload,
                Some(cap.owner_user),
                Some(cap.issued_by_session),
                cap.bound_to_task,
                None,
            ))
            .await?;
        Ok(())
    }

    async fn emit_attenuated(&self, cap: &Capability) -> Result<(), CapabilityError> {
        let payload = audit_proto::CapabilityAttenuatedPayload {
            new_capability_id: cap.id.0.to_string(),
            parent_id: cap.parent_id.map(|p| p.0.to_string()).unwrap_or_default(),
            grant_kind: grant_kind_str(&cap.grant).to_string(),
            binding: binding_label(cap),
        };
        self.audit
            .append(build_event(
                payload,
                Some(cap.owner_user),
                Some(cap.issued_by_session),
                cap.bound_to_task,
                None,
            ))
            .await?;
        Ok(())
    }

    async fn emit_denied(
        &self,
        id: CapabilityId,
        required_kind: &str,
        reason: &str,
        context: &CheckContext,
        capability_existed: bool,
    ) -> Result<(), CapabilityError> {
        let payload = audit_proto::CapabilityDeniedPayload {
            capability_id: if capability_existed {
                id.0.to_string()
            } else {
                String::new()
            },
            required_grant_kind: required_kind.to_string(),
            reason: reason.to_string(),
            calling_task: context
                .calling_task
                .map(|t| t.0.to_string())
                .unwrap_or_default(),
            calling_session: context.calling_session.0.to_string(),
            calling_sandbox: context
                .calling_sandbox
                .map(|s| s.0.to_string())
                .unwrap_or_default(),
        };
        self.audit
            .append(build_event(
                payload,
                None,
                Some(context.calling_session),
                context.calling_task,
                context.calling_sandbox,
            ))
            .await?;
        Ok(())
    }
}

// =============================================================================
// Helpers
// =============================================================================

fn build_capability(
    grant: CapabilityGrant,
    parent_id: Option<CapabilityId>,
    binding: CapabilityBinding,
    owner: UserId,
    issued_by: SessionId,
    expires_at: Option<OffsetDateTime>,
    label: String,
) -> Result<Capability, CapabilityError> {
    let (bound_to_task, bound_to_session) = split_binding(&binding);
    Ok(Capability {
        id: CapabilityId(Uuid::new_v4()),
        parent_id,
        grant,
        bound_to_task,
        bound_to_session,
        owner_user: owner,
        issued_by_session: issued_by,
        issued_at: OffsetDateTime::now_utc(),
        expires_at,
        revoked_at: None,
        revoke_reason: None,
        label,
    })
}

fn split_binding(binding: &CapabilityBinding) -> (Option<TaskId>, Option<SessionId>) {
    match binding {
        CapabilityBinding::Task(t) => (Some(*t), None),
        CapabilityBinding::Session(s) => (None, Some(*s)),
        CapabilityBinding::User(_) => (None, None),
    }
}

fn binding_matches_template_kind(binding: &CapabilityBinding, kind: BindingKind) -> bool {
    matches!(
        (binding, kind),
        (CapabilityBinding::Task(_), BindingKind::TaskBound)
            | (CapabilityBinding::Session(_), BindingKind::SessionBound)
            | (CapabilityBinding::User(_), BindingKind::UserBound)
    )
}

fn binding_label(cap: &Capability) -> String {
    let kind = if cap.bound_to_task.is_some() {
        BindingKind::TaskBound
    } else if cap.bound_to_session.is_some() {
        BindingKind::SessionBound
    } else {
        BindingKind::UserBound
    };
    binding_kind_str(kind).to_string()
}

fn label_uniquifier(binding: &CapabilityBinding) -> String {
    match binding {
        CapabilityBinding::Task(t) => t.0.to_string(),
        CapabilityBinding::Session(s) => s.0.to_string(),
        CapabilityBinding::User(u) => u.0.to_string(),
    }
}

/// Returns `Ok(())` if the capability's binding matches the caller's
/// context; otherwise returns the audit-payload reason string.
fn check_binding(cap: &Capability, ctx: &CheckContext) -> Result<(), &'static str> {
    if let Some(bound_session) = cap.bound_to_session {
        if ctx.calling_session != bound_session {
            return Err("binding_mismatch");
        }
        return Ok(());
    }
    if let Some(bound_task) = cap.bound_to_task {
        match ctx.calling_task {
            Some(t) if t == bound_task => return Ok(()),
            _ => return Err("binding_mismatch"),
        }
    }
    // User-bound: ownership is enforced at the IPC layer, not here.
    Ok(())
}
