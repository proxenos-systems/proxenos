// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The SQLite-backed [`RecipeRegistry`] implementation (v1.0/phase-4
//! milestone 4.2).
//!
//! `SqliteRecipeRegistry` mirrors `SqlitePoolRegistry`: a `RecipeStore` over
//! the shared SQLite pool plus an `Arc<dyn AuditLog>`. The store owns the
//! SQL; this layer adds audit emission and actor attribution.
//!
//! **Audit is appended after the row commits.** [`AuditLog::append`] takes
//! its own connection and `BEGIN IMMEDIATE` / `COMMIT`, so it cannot enlist
//! in the store's write — the row commits first, then the event is appended
//! (the `SqlitePoolRegistry` pattern). Both 4.2 kinds are operator-driven
//! and carry the acting session.

use crate::codec::{decode_recipe, encode_recipe};
use crate::error::RecipeError;
use crate::registry::RecipeRegistry;
use crate::store::RecipeStore;
use crate::types::HarnessRecipe;
use async_trait::async_trait;
use proxenos_audit::{AuditLog, build_event};
use proxenos_proto::audit as audit_proto;
use proxenos_sandbox::SandboxKindRequest;
use proxenos_sandbox::codec::kind_request_str;
use proxenos_types::{RecipeId, SessionId};
use sqlx::SqlitePool;
use std::sync::Arc;
use uuid::Uuid;

/// SQLite-backed recipe registry: a `RecipeStore` plus an audit log.
pub struct SqliteRecipeRegistry {
    store: RecipeStore,
    audit: Arc<dyn AuditLog>,
}

impl SqliteRecipeRegistry {
    /// Construct over a `pool` from `proxenos_store::Store::open` (migration
    /// `0005` applied) and the daemon's audit log.
    pub fn new(pool: SqlitePool, audit: Arc<dyn AuditLog>) -> Self {
        Self {
            store: RecipeStore::new(pool),
            audit,
        }
    }

    /// Silently insert the given recipes, skipping any whose name already
    /// exists (conflict-idempotent) — the daemon's seeding primitive
    /// (v1.0/7.4). The daemon is the sole caller and the authoritative source
    /// of *what* gets seeded: it makes one call here per seed *generation*, each
    /// behind its own state-dir sentinel (the `claude-code`, `pi`, and
    /// `opencode` brokered defaults — `proxenos-daemon/src/main.rs`).
    ///
    /// **Silent** — no `recipe.registered` audit (the capability-template-seed
    /// precedent: a startup system action, not an operator request, and there
    /// is no acting session to attribute).
    ///
    /// The per-generation sentinel makes seeding idempotent AND
    /// operator-removable: an operator who deletes a default recipe does NOT get
    /// it back on the next restart (the sentinel persists even though the row is
    /// gone), while a later generation's seed still lands exactly once. This
    /// method only guarantees it never duplicates within a single seed.
    pub async fn seed_recipes(&self, recipes: &[crate::HarnessRecipe]) -> Result<u32, RecipeError> {
        let mut inserted = 0;
        for recipe in recipes {
            match self.store.insert_recipe(recipe).await {
                Ok(_) => inserted += 1,
                // Already present (an enabled recipe of that name exists) —
                // idempotent, not an error.
                Err(RecipeError::Conflict(_)) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(inserted)
    }
}

/// A recipe whose kind does not exist is refused where one is registered, changed
/// or launched. Not in [`HarnessRecipe::validate`], which every read runs too: a
/// stored one would then hide all the others from a list.
pub fn refuse_unknown_kind(kind: SandboxKindRequest) -> Result<(), RecipeError> {
    match kind {
        SandboxKindRequest::Unknown(_) => {
            Err(RecipeError::InvalidEncoding(proxenos_sandbox::UNKNOWN_KIND))
        }
        _ => Ok(()),
    }
}

#[async_trait]
impl RecipeRegistry for SqliteRecipeRegistry {
    // ---- reads --------------------------------------------------------------

    async fn get_recipe(&self, id: &RecipeId) -> Result<Option<HarnessRecipe>, RecipeError> {
        self.store.get_recipe(id).await
    }

    async fn list_recipes(
        &self,
        include_disabled: bool,
    ) -> Result<Vec<HarnessRecipe>, RecipeError> {
        self.store.list_recipes(include_disabled).await
    }

    // ---- management ---------------------------------------------------------

    async fn register_recipe(
        &self,
        descriptor: HarnessRecipe,
        actor: SessionId,
    ) -> Result<RecipeId, RecipeError> {
        refuse_unknown_kind(descriptor.kind_requested)?;
        let recipe = HarnessRecipe {
            // Server-assigned; the caller's id field is ignored (clients
            // never assert server-assigned identity).
            id: RecipeId(Uuid::new_v4()),
            ..descriptor
        };
        let recipe_content_hash = self.store.insert_recipe(&recipe).await?;
        let payload = audit_proto::RecipeRegisteredPayload {
            recipe_id: recipe.id.0.to_string(),
            name: recipe.name.clone(),
            recipe_version: recipe.recipe_version.clone(),
            recipe_content_hash,
            kind_requested: kind_request_str(recipe.kind_requested).to_string(),
        };
        self.audit
            .append(build_event(payload, None, Some(actor), None, None))
            .await?;
        Ok(recipe.id)
    }

    async fn update_recipe(
        &self,
        descriptor: HarnessRecipe,
        expected_content_hash: &str,
        actor: SessionId,
    ) -> Result<String, RecipeError> {
        refuse_unknown_kind(descriptor.kind_requested)?;
        let stored = self
            .store
            .get_stored(&descriptor.id)
            .await?
            .ok_or(RecipeError::NotFound("recipe"))?;
        // The STORED bytes, never a re-encode: a client that decoded with a
        // field it does not know dropped computes another hash, and is
        // refused rather than allowed to reset that field.
        let prior_content_hash = crate::hash_of_encoded(&stored);
        if prior_content_hash != expected_content_hash {
            return Err(RecipeError::Stale(crate::store::STALE));
        }
        let old = decode_recipe(&stored)?;
        if encode_recipe(&descriptor)? == stored {
            return Ok(prior_content_hash);
        }
        let recipe_content_hash = self.store.update_recipe(&descriptor, &stored).await?;
        let diff = crate::diff::diff(&old, &descriptor);
        let payload = audit_proto::RecipeUpdatedPayload {
            recipe_id: descriptor.id.0.to_string(),
            name: descriptor.name.clone(),
            prior_content_hash,
            recipe_content_hash: recipe_content_hash.clone(),
            changed_fields: diff
                .changed_fields
                .iter()
                .map(|f| (*f).to_owned())
                .collect(),
            changes: diff
                .changes
                .into_iter()
                .map(|c| audit_proto::RecipeFieldChange {
                    field: c.field.to_owned(),
                    old_value: c.old_value,
                    new_value: c.new_value,
                    added: c.added,
                    removed: c.removed,
                })
                .collect(),
        };
        self.audit
            .append(build_event(payload, None, Some(actor), None, None))
            .await?;
        Ok(recipe_content_hash)
    }

    async fn remove_recipe(&self, id: &RecipeId, actor: SessionId) -> Result<(), RecipeError> {
        let stored = self
            .store
            .get_stored(id)
            .await?
            .ok_or(RecipeError::NotFound("recipe"))?;
        let (name, recipe_content_hash) = self.store.remove_recipe(id, &stored).await?;
        let payload = audit_proto::RecipeRemovedPayload {
            recipe_id: id.0.to_string(),
            name,
            recipe_content_hash,
        };
        self.audit
            .append(build_event(payload, None, Some(actor), None, None))
            .await?;
        Ok(())
    }
}
