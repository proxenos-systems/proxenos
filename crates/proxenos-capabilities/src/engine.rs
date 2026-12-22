// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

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
use crate::seal::{MintPermit, SessionSeal};
use crate::store::CapabilityStore;
use crate::{BindingKind, Capability, CapabilityBinding, CapabilityTemplate, CheckContext};
use async_trait::async_trait;
use proxenos_audit::{AuditLog, build_event};
use proxenos_proto::audit as audit_proto;
use proxenos_types::{CapabilityId, CapabilityTemplateId, SessionId, TaskId, UserId};
use sqlx::SqlitePool;
use std::collections::HashSet;
use std::sync::Arc;
use time::OffsetDateTime;
use uuid::Uuid;

/// The capability engine. Composed from a [`CapabilityStore`] + an
/// [`AuditLog`]; held by `proxenos-kernel` from milestone 2.6 onward.
#[async_trait]
pub trait CapabilityEngine: Send + Sync {
    /// Issue a new root capability. Used for template instantiation
    /// and direct user-level grants. Emits `capability.issued`.
    ///
    /// Refused [`CapabilityError::NotAuthorized`] when `binding` names, or
    /// `issued_by` is, a session [`Self::revoke_session_capabilities`] has
    /// sealed (every mint path below does the same).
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
    ///
    /// Every row names the capability's owner and `actor_session` (the
    /// requestor: each door that reaches here revokes only what the
    /// session's own user owns). The revocation commits BEFORE its rows, so a
    /// failed append leaves it revoked with that row lost (logged at ERROR,
    /// the rest still appended, the first error returned): a revoke always
    /// takes effect, and is unrecorded only under an audit-store fault
    /// (`future/0156`).
    ///
    /// Holds the session seal's write side across its walk and rows, so an
    /// attenuation under the revoked subtree lands wholly before the walk
    /// (and is revoked with it) or wholly after (and is refused); every mint
    /// waits while it runs (`owed/release-readiness/t13/11`).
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

    /// The user's LIVE, USER-bound capabilities of the given grant kinds —
    /// not revoked, bound to neither a session nor a task. Expiry is the
    /// caller's to judge.
    ///
    /// Added at gortyn/4.4 for the host-side agent door, which has no session
    /// to list by and must find the owner's armed pair per request. Read-only,
    /// an additive extension of the closed trait (the `find_session_template`
    /// precedent). It does NOT authorize anything: it finds CANDIDATES, and
    /// [`Self::check`] stays the judge — a row that is revoked between this
    /// call and that one fails the check, which is the authoritative read.
    async fn list_live_user_bound(
        &self,
        user: UserId,
        grant_kinds: &[&str],
    ) -> Result<Vec<Capability>, CapabilityError>;

    /// Find a role's session-bound template carrying the given
    /// `grant_kind` discriminant (the [`crate::grant_kind_str`] string),
    /// or `None` if the role has no such template.
    ///
    /// Added in v1.0/4.3 for the kernel's `recipe_launch`: it pre-issues
    /// a `SandboxLifecycle` capability via [`Self::issue_from_template`]
    /// (so a launch-minted lifecycle capability is provenance-identical
    /// to a session-open-instantiated one) and needs the template id,
    /// which only [`Self::instantiate_session_capabilities`] could reach
    /// before. Read-only; an additive extension of the closed trait.
    async fn find_session_template(
        &self,
        role_id: &str,
        grant_kind: &str,
    ) -> Result<Option<CapabilityTemplate>, CapabilityError>;

    /// Instantiate the session-bound capability templates attached to
    /// each role in `role_ids` for the new session. Returns the
    /// freshly-issued capability ids in template-traversal order. Each
    /// instantiation emits its own `capability.issued` audit entry via
    /// the underlying [`Self::issue_from_template`].
    ///
    /// Called by the kernel during session open, after
    /// `IdentityStore::open_session` returns. Roles that have no
    /// session-bound templates contribute zero capabilities. Roles
    /// unknown to the templates table contribute zero too — the engine
    /// neither errors nor warns, mirroring the seeder's "no-clobber"
    /// stance toward unfamiliar rows.
    async fn instantiate_session_capabilities(
        &self,
        role_ids: &[String],
        owner: UserId,
        session: SessionId,
    ) -> Result<Vec<CapabilityId>, CapabilityError>;

    /// Revoke every capability bound to `session`, cascading through
    /// `parent_id` to any descendants. Returns the count of newly-
    /// revoked rows. Each newly-revoked row emits `capability.revoked`;
    /// the audit's `cascade_count` carries N on a root and 0 on
    /// descendants per the lifecycle audit's forensic rule.
    ///
    /// Called by the kernel before `IdentityStore::close_session`.
    ///
    /// It SEALS `session` first (`owed/release-readiness/t13/11`): from then
    /// on every mint path refuses a capability bound to, or issued by, that
    /// session. The seal waits for any mint already under way, so each mint
    /// either landed before the snapshot below or is refused. A landed mint
    /// BOUND to the session is revoked here; one only ISSUED by it (bound to
    /// a task or the user) is not swept by this call (the snapshot reads
    /// `bound_to_session`) unless its parent is. A task that outlives its
    /// session (an async launch job) can mint nothing after the close.
    ///
    /// A root whose revocation or rows fail, or a capability whose stored row
    /// cannot be read, does not stop the rest
    /// (`owed/release-readiness/t13/15`). Every root is tried once, then every
    /// other live capability of `session` that no walk has revoked: one in a
    /// loop of damaged parent ids, or below a root whose walk failed. This
    /// second pass ends at the first storage error other than a column that
    /// cannot be decoded: with the database locked every try waits. The first
    /// error is returned at the end; only a read that fails whole (the store
    /// does not answer) returns before any root.
    ///
    /// What is revoked is what a walk that succeeds reaches. A walk starts only
    /// from a row that reads as live and bound to `session`, with a readable
    /// owner and its id in the spelling proxd writes. It goes down by stored
    /// parent ids, matched as text. It can fail whole on one unreadable id
    /// below its start, or when the database fails. So damaged rows or a
    /// failing database can leave capabilities live, and not always with an
    /// error: a damaged `revoked_at`, session id or parent id can hide a row,
    /// and what is below it, from a close that returns `Ok`.
    ///
    /// Rows name `session` and the owner of the capability their walk started
    /// from, as [`CapabilityEngine::revoke`]'s do.
    async fn revoke_session_capabilities(
        &self,
        session: SessionId,
        reason: &str,
    ) -> Result<u32, CapabilityError>;

    /// A receiver for the engine's revocation GENERATION: a counter that
    /// moves after each revocation ([`Self::revoke`], and each walk of
    /// [`Self::revoke_session_capabilities`], descendants included), after its
    /// store write and its `capability.revoked` rows, on every exit.
    ///
    /// Added for `owed/release-readiness/t13/04`: a holder of an authority
    /// that outlives one check (a live egress tunnel) subscribes BEFORE its
    /// check and re-runs [`Self::check`] when the generation moves. It names
    /// no capability, so a holder never needs to know which rows a cascade
    /// reached, and a `watch` never drops the "changed" bit the way a
    /// lagging broadcast drops values. No default: an implementer whose
    /// signal never fires would leave every such holder open.
    fn revocations(&self) -> tokio::sync::watch::Receiver<u64>;
}

/// Default implementation of [`CapabilityEngine`].
pub struct CapabilityEngineImpl {
    store: CapabilityStore,
    audit: Arc<dyn AuditLog>,
    /// The revocation generation ([`CapabilityEngine::revocations`]).
    revocations: tokio::sync::watch::Sender<u64>,
    /// Sessions [`CapabilityEngine::revoke_session_capabilities`] has sealed
    /// (`owed/release-readiness/t13/11`). A mint holds the READ side across
    /// its seal check, its store insert and its audit row (`attenuate` from
    /// its parent load); both revoke paths hold the WRITE side across their
    /// walk and rows, the session close from its seal on. So a mint never
    /// interleaves with a seal or a cascade, unless its future is dropped
    /// mid-insert ([`CapabilityStore::insert_capability`]), and while a revoke
    /// runs or waits, every mint in every session waits for it. Never pruned: one id
    /// per closed session for the life of the process. The insert takes a
    /// [`MintPermit`], so one with no permit, or after its permit is dropped,
    /// does not compile (`owed/release-readiness/t9/71`); that the permit came
    /// from this seal is held by reading.
    sealed: SessionSeal,
}

impl CapabilityEngineImpl {
    /// Construct the engine over an existing pool and audit log.
    pub fn new(pool: SqlitePool, audit: Arc<dyn AuditLog>) -> Self {
        Self {
            store: CapabilityStore::new(pool),
            audit,
            revocations: tokio::sync::watch::Sender::new(0),
            sealed: SessionSeal::new(),
        }
    }

    /// A guard that moves the revocation generation when its scope ends: after
    /// a revocation's store write AND its `capability.revoked` rows, so a
    /// holder woken by THIS move records its `capability.denied` after this
    /// revocation's rows, and on every exit (an error, or the future dropped
    /// mid-write), because a commit can land and still report an error. (A
    /// concurrent move, an expiry wake or a fresh CONNECT can still judge the
    /// revoked row before its `capability.revoked` lands.) A spurious move only
    /// costs its holders one re-check.
    fn revocation_bump(&self) -> RevocationBump<'_> {
        RevocationBump(&self.revocations)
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
            self.store.insert_template(&candidate, now).await?;
            inserted += 1;
        }
        Ok(inserted)
    }
}

#[async_trait]
impl CapabilityEngine for CapabilityEngineImpl {
    // CONTRACT (ADR 0007): this mints `grant` as a fresh ROOT capability
    // (`parent_id = None`) with NO check that the issuer holds subsuming
    // authority -- by design: it is how SCOPED, per-resource capabilities
    // the issuer does not itself hold are minted (e.g. a `CredentialUse`
    // per credential handle; a `SandboxExec` per sandbox in 4.8). v1 does
    // NOT bound issue-authority at the wire (the IPC `IssueCapability` RPC
    // reaches this directly); v1 safety rests on `CapabilityIssue` being
    // seeded owner-only and on sandboxes being unable to open a session
    // (ADR 0007 D1), so the only holder is the host owner = trust root. A
    // real delegation bound for the non-root principals of v2/v3 is
    // deferred -- see docs/architecture/capabilities.md and docs/future.
    async fn issue(
        &self,
        grant: CapabilityGrant,
        binding: CapabilityBinding,
        owner: UserId,
        issued_by: SessionId,
        expires_at: Option<OffsetDateTime>,
        label: String,
    ) -> Result<Capability, CapabilityError> {
        let permit = self.sealed.admit(binding, issued_by).await?;
        let cap = build_capability(&permit, grant, None, owner, expires_at, label)?;
        self.store.insert_capability(&permit, &cap).await?;
        self.emit_issued(&cap).await?;
        drop(permit);
        Ok(cap)
    }

    async fn issue_from_template(
        &self,
        template_id: CapabilityTemplateId,
        binding: CapabilityBinding,
        owner: UserId,
        issued_by: SessionId,
    ) -> Result<Capability, CapabilityError> {
        let permit = self.sealed.admit(binding, issued_by).await?;
        let template = self
            .store
            .get_template(template_id)
            .await?
            .ok_or(CapabilityError::TemplateNotFound)?;
        if !binding_matches_template_kind(permit.binding(), template.binding_kind) {
            return Err(CapabilityError::InvalidBinding(
                "binding kind does not match template binding kind",
            ));
        }
        let label = format!(
            "{}{}",
            template.label_prefix,
            label_uniquifier(permit.binding())
        );
        let cap = build_capability(
            &permit,
            template.grant,
            None,
            owner,
            /* expires_at */ None,
            label,
        )?;
        self.store.insert_capability(&permit, &cap).await?;
        self.emit_issued(&cap).await?;
        drop(permit);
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
        let permit = self.sealed.admit(binding, issued_by).await?;
        let parent = self
            .store
            .get_capability(parent_id)
            .await?
            .ok_or(CapabilityError::NotFound)?;
        if parent.revoked_at.is_some() {
            return Err(CapabilityError::Revoked);
        }
        if let Some(exp) = parent.expires_at
            && exp <= OffsetDateTime::now_utc()
        {
            return Err(CapabilityError::Expired);
        }
        if !child_grant.is_at_most_as_permissive_as(&parent.grant) {
            return Err(CapabilityError::AttenuationOverreach);
        }
        let cap = build_capability(
            &permit,
            child_grant,
            Some(parent_id),
            parent.owner_user,
            expires_at,
            label,
        )?;
        self.store.insert_capability(&permit, &cap).await?;
        self.emit_attenuated(&cap).await?;
        drop(permit);
        Ok(cap)
    }

    async fn revoke(
        &self,
        id: CapabilityId,
        reason: String,
        actor_session: SessionId,
    ) -> Result<u32, CapabilityError> {
        // Confirm the capability exists; the cascade helper would also
        // return NotFound for a missing root, but a pre-check makes the
        // error path explicit. Its owner is the requestor the rows name, read
        // here, outside the lock: a row's owner never changes.
        let Some(root) = self.store.get_capability(id).await? else {
            return Err(CapabilityError::NotFound);
        };
        // The write side across the walk and its rows: an `attenuate` (which
        // holds the read side from its parent load to its row) lands wholly
        // before the walk, which then revokes its child, or wholly after,
        // and sees the parent revoked. Declared before the bump, so the bump
        // fires first, still under the lock.
        let _walk = self.sealed.write().await;
        let _bump = self.revocation_bump();
        let now = OffsetDateTime::now_utc();
        let revoked = self
            .store
            .mark_descendants_revoked(id, now, &reason)
            .await?;
        self.append_revoked_rows(&revoked, &reason, root.owner_user, actor_session)
            .await?;
        Ok(revoked.len() as u32)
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
                self.emit_denied_fail_closed(id, &required_kind, "not_found", &context, None)
                    .await;
                return Err(CapabilityError::NotFound);
            }
        };

        if cap.revoked_at.is_some() {
            self.emit_denied_fail_closed(id, &required_kind, "revoked", &context, Some(&cap))
                .await;
            return Err(CapabilityError::Revoked);
        }
        if let Some(exp) = cap.expires_at
            && exp <= OffsetDateTime::now_utc()
        {
            self.emit_denied_fail_closed(id, &required_kind, "expired", &context, Some(&cap))
                .await;
            return Err(CapabilityError::Expired);
        }
        if let Err(reason) = check_binding(&cap, &context) {
            self.emit_denied_fail_closed(id, &required_kind, reason, &context, Some(&cap))
                .await;
            return Err(CapabilityError::BindingMismatch);
        }
        if !required.is_at_most_as_permissive_as(&cap.grant) {
            self.emit_denied_fail_closed(
                id,
                &required_kind,
                "grant_exceeded",
                &context,
                Some(&cap),
            )
            .await;
            return Err(CapabilityError::GrantExceeded);
        }

        let payload = audit_proto::CapabilityCheckedPayload {
            capability_id: id.0.to_string(),
            required_grant_kind: required_kind,
            calling_task: context
                .calling_task
                .map(|t| t.0.to_string())
                .unwrap_or_default(),
            calling_session: context
                .calling_session
                .map(|s| s.0.to_string())
                .unwrap_or_default(),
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
                context.calling_session,
                context.calling_task,
                context.calling_sandbox,
            ))
            .await?;
        // O2 (gortyn/phase-6): the pass reports the rung the engine JUDGED —
        // this row, read once above — never a later read of it.
        let agent_approval = match cap.grant {
            CapabilityGrant::AgentBrokering { approval } => Some(approval),
            _ => None,
        };
        Ok(CapabilityCheckPass::new(
            id,
            entry.timestamp,
            entry.sequence,
            agent_approval,
            cap.expires_at,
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

    async fn list_live_user_bound(
        &self,
        user: UserId,
        grant_kinds: &[&str],
    ) -> Result<Vec<Capability>, CapabilityError> {
        self.store.list_live_user_bound(user, grant_kinds).await
    }

    async fn find_session_template(
        &self,
        role_id: &str,
        grant_kind: &str,
    ) -> Result<Option<CapabilityTemplate>, CapabilityError> {
        let templates = self
            .store
            .list_templates_for_role_binding(role_id, BindingKind::SessionBound)
            .await?;
        Ok(templates
            .into_iter()
            .find(|t| grant_kind_str(&t.grant) == grant_kind))
    }

    async fn instantiate_session_capabilities(
        &self,
        role_ids: &[String],
        owner: UserId,
        session: SessionId,
    ) -> Result<Vec<CapabilityId>, CapabilityError> {
        let mut issued: Vec<CapabilityId> = Vec::new();
        for role_id in role_ids {
            let templates = self
                .store
                .list_templates_for_role_binding(role_id, BindingKind::SessionBound)
                .await?;
            for template in templates {
                let cap = self
                    .issue_from_template(
                        template.id,
                        CapabilityBinding::Session(session),
                        owner,
                        session,
                    )
                    .await?;
                issued.push(cap.id);
            }
        }
        Ok(issued)
    }

    async fn revoke_session_capabilities(
        &self,
        session: SessionId,
        reason: &str,
    ) -> Result<u32, CapabilityError> {
        // Seal before the snapshot, and hold the write side to the last row:
        // it waits out every mint already holding the read side, so the
        // snapshot sees each of them; every later mint for this session is
        // refused; and an `attenuate` under one of its roots lands wholly
        // before the walk or wholly after it (as in `revoke`).
        let mut sealed = self.sealed.write().await;
        sealed.insert(session);
        let mut first_err: Option<CapabilityError> = None;
        let mut live = Vec::new();
        for row in self.store.list_live_for_close(session).await? {
            match row {
                Ok(cap) => {
                    let parent = cap.parent_id.unwrap_or_else(|e| {
                        tracing::error!(
                            capability_id = %cap.id.0,
                            error = %e,
                            "session close: a capability's parent id cannot be read; the \
                             capability is revoked as one with no parent"
                        );
                        first_err.get_or_insert(e);
                        None
                    });
                    live.push((cap.id, parent, cap.owner_user));
                }
                Err((id, e)) => {
                    // As for a root that fails below: the rest must not stay
                    // live because this row is damaged (t13/15).
                    tracing::error!(
                        capability_id = %id,
                        error = %e,
                        "session close: a capability's row cannot be read; it may still be \
                         live, the others are still tried"
                    );
                    first_err.get_or_insert(e);
                }
            }
        }
        // The "roots" within the session first: live caps whose parent is
        // absent, unreadable, bound to a different session/task, already
        // revoked, or skipped above. Cascading from each root sweeps through
        // any descendants (including task-bound children of session-bound
        // parents), so for sound rows the second pass finds nothing left.
        let live_ids: HashSet<CapabilityId> = live.iter().map(|(id, _, _)| *id).collect();
        let (roots, others): (Vec<_>, Vec<_>) = live
            .into_iter()
            .partition(|(_, parent, _)| parent.is_none_or(|parent| !live_ids.contains(&parent)));
        let walks = roots
            .into_iter()
            .map(|cap| (cap, true))
            .chain(others.into_iter().map(|cap| (cap, false)));

        let now = OffsetDateTime::now_utc();
        let mut total: u32 = 0;
        let mut done: HashSet<CapabilityId> = HashSet::new();
        for ((id, _, owner), is_root) in walks {
            if done.contains(&id) {
                continue;
            }
            // One move per walk, after its rows: a tunnel under an early root
            // is cut without waiting for the rest of the cascade.
            let _bump = self.revocation_bump();
            let revoked = match self.store.mark_descendants_revoked(id, now, reason).await {
                Ok(revoked) => revoked,
                // Past the roots, the close ends at the first storage error
                // other than a column that cannot be decoded. With the
                // database locked every walk waits out the busy timeout, and
                // the seal's write side holds every mint out meanwhile. A
                // refusal of one row alone, by a trigger for example, would
                // end the pass too; no migration makes one.
                Err(e @ CapabilityError::Storage(_))
                    if !is_root
                        && !matches!(
                            e,
                            CapabilityError::Storage(sqlx::Error::ColumnDecode { .. })
                        ) =>
                {
                    tracing::error!(
                        capability_id = %id.0,
                        error = %e,
                        "session close: the database failed a revoke past the session's roots; \
                         this capability and those not tried yet may still be live"
                    );
                    first_err.get_or_insert(e);
                    break;
                }
                Err(e) => {
                    // A later one must not stay live under a closed session
                    // because this one failed (t13/15).
                    tracing::error!(
                        capability_id = %id.0,
                        error = %e,
                        "session close: revoking a capability failed; it may still be live, \
                         the others are still tried"
                    );
                    first_err.get_or_insert(e);
                    continue;
                }
            };
            done.extend(&revoked);
            total += revoked.len() as u32;
            if let Err(e) = self
                .append_revoked_rows(&revoked, reason, owner, session)
                .await
            {
                first_err.get_or_insert(e);
            }
        }
        match first_err {
            Some(e) => Err(e),
            None => Ok(total),
        }
    }

    fn revocations(&self) -> tokio::sync::watch::Receiver<u64> {
        self.revocations.subscribe()
    }
}

/// See [`CapabilityEngineImpl::revocation_bump`].
struct RevocationBump<'a>(&'a tokio::sync::watch::Sender<u64>);

impl Drop for RevocationBump<'_> {
    fn drop(&mut self) {
        self.0
            .send_modify(|generation| *generation = generation.wrapping_add(1));
    }
}

// =============================================================================
// Audit emission helpers
// =============================================================================

impl CapabilityEngineImpl {
    /// One revocation's `capability.revoked` rows, root first, attributed to
    /// the requestor. The revocation has already committed, so a failed
    /// append loses only its own row: the rest are still appended, each loss
    /// is logged at ERROR, and the first error is returned (`future/0156`).
    async fn append_revoked_rows(
        &self,
        revoked: &[CapabilityId],
        reason: &str,
        actor_user: UserId,
        actor_session: SessionId,
    ) -> Result<(), CapabilityError> {
        let cascade_count = revoked.len() as u32;
        let mut first_err: Option<CapabilityError> = None;
        for (idx, id) in revoked.iter().enumerate() {
            let payload = audit_proto::CapabilityRevokedPayload {
                capability_id: id.0.to_string(),
                reason: reason.to_string(),
                cascade_count: if idx == 0 { cascade_count } else { 0 },
            };
            let event = build_event(payload, Some(actor_user), Some(actor_session), None, None);
            if let Err(e) = self.audit.append(event).await {
                tracing::error!(
                    capability_id = %id.0,
                    error = %e,
                    kind = "capability.revoked",
                    "audit append FAILED; the capability is revoked, its record lost"
                );
                first_err.get_or_insert(e.into());
            }
        }
        match first_err {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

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

    /// `cap` is the capability the denial is ABOUT, when one was found — it
    /// supplies both the row's `capability_id` and, for a session-less caller
    /// only, the actor user.
    ///
    /// A SESSIONED caller's denial still names no user, and that is
    /// deliberate: the caller may be attempting a capability owned by someone
    /// else, and naming the owner would pin a cross-user attempt on its
    /// victim. A session-less caller has no other local principal to name, and
    /// its own ownership is what let it reach the door at all.
    async fn emit_denied(
        &self,
        id: CapabilityId,
        required_kind: &str,
        reason: &str,
        context: &CheckContext,
        cap: Option<&Capability>,
    ) -> Result<(), CapabilityError> {
        let payload = audit_proto::CapabilityDeniedPayload {
            capability_id: if cap.is_some() {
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
            calling_session: context
                .calling_session
                .map(|s| s.0.to_string())
                .unwrap_or_default(),
            calling_sandbox: context
                .calling_sandbox
                .map(|s| s.0.to_string())
                .unwrap_or_default(),
        };
        let actor_user = match (context.calling_session, cap) {
            (None, Some(c)) => Some(c.owner_user),
            _ => None,
        };
        self.audit
            .append(build_event(
                payload,
                actor_user,
                context.calling_session,
                context.calling_task,
                context.calling_sandbox,
            ))
            .await?;
        Ok(())
    }

    /// Emit a `capability.denied` event, failing **closed**: if the audit
    /// append itself fails we log loudly but do NOT propagate the audit
    /// error, so the caller still returns the substantive denial.
    ///
    /// Letting an audit-write failure escape from a deny path (the old
    /// `emit_denied(...).await?`) collapsed the denial into
    /// `CapabilityError::AuditWrite`, which the dispatch layer maps to the
    /// retryable wire code `internal` — a caller could then retry past a
    /// deny it was never told about. The decision must survive even when
    /// we cannot record it. The lost audit *record* is surfaced via the
    /// error log; a structured health-degraded alarm is deferred (see
    /// `docs/future/0004-audit-sequence-reservation.md`).
    async fn emit_denied_fail_closed(
        &self,
        id: CapabilityId,
        required_kind: &str,
        reason: &str,
        context: &CheckContext,
        cap: Option<&Capability>,
    ) {
        if let Err(audit_err) = self
            .emit_denied(id, required_kind, reason, context, cap)
            .await
        {
            tracing::error!(
                error = %audit_err,
                capability_id = %id.0,
                reason,
                "audit append FAILED during capability denial — failing closed, deny record lost"
            );
        }
    }
}

// =============================================================================
// Helpers
// =============================================================================

/// The row for a mint, bound and issued as its `permit` was checked.
fn build_capability(
    permit: &MintPermit<'_>,
    grant: CapabilityGrant,
    parent_id: Option<CapabilityId>,
    owner: UserId,
    expires_at: Option<OffsetDateTime>,
    label: String,
) -> Result<Capability, CapabilityError> {
    let (bound_to_task, bound_to_session) = split_binding(permit.binding());
    Ok(Capability {
        id: CapabilityId(Uuid::new_v4()),
        parent_id,
        grant,
        bound_to_task,
        bound_to_session,
        owner_user: owner,
        issued_by_session: permit.issued_by(),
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
        // `!=` over the whole `Option`, deliberately: a session-less caller
        // (`None`) does NOT satisfy a session binding. Matching on
        // `if let Some(c) = ctx.calling_session && c != bound_session` would
        // let `None` fall through and pass.
        if ctx.calling_session != Some(bound_session) {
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
