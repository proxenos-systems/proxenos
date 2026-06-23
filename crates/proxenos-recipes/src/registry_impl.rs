// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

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

use crate::error::RecipeError;
use crate::registry::RecipeRegistry;
use crate::store::RecipeStore;
use crate::types::HarnessRecipe;
use async_trait::async_trait;
use proxenos_audit::{AuditLog, build_event};
use proxenos_proto::audit as audit_proto;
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

    /// Insert the v1.0 default recipe ([`claude_code_broker_recipe`] — the
    /// brokered `claude-code`) if absent, returning the number inserted
    /// (v1.0/phase-4 milestone 4.6; narrowed to the brokered default at
    /// v1.0/0.10.5, when the direct `claude-code-local` seed was retired —
    /// `docs/future/0016`).
    ///
    /// **Silent** — no `recipe.registered` audit (the capability-template-seed
    /// precedent: a startup system action, not an operator request, and there
    /// is no acting session to attribute). Self-idempotent: a name conflict
    /// (the recipe already exists) is treated as already-seeded, not an error.
    /// The **daemon** gates seeding on a state-dir sentinel so that an operator
    /// who deletes a default recipe does NOT get it back on the next restart;
    /// this method only guarantees it never duplicates within a single seed.
    ///
    /// [`claude_code_broker_recipe`]: crate::claude_code_broker_recipe
    pub async fn seed_default_recipes(&self) -> Result<u32, RecipeError> {
        self.seed_recipes(&[crate::claude_code_broker_recipe()])
            .await
    }

    /// Silently insert the given recipes, skipping any whose name already
    /// exists (conflict-idempotent). The generalized seeding primitive
    /// (v1.0/7.4): the daemon gates each seed *generation* behind its own
    /// state-dir sentinel, so an operator-removed recipe from one
    /// generation stays removed while a later generation's seed still
    /// lands once. Same posture as [`Self::seed_default_recipes`] (which
    /// delegates here): silent, no audit, never duplicates within a seed.
    pub async fn seed_recipes(&self, recipes: &[crate::HarnessRecipe]) -> Result<u32, RecipeError> {
        let mut inserted = 0;
        for recipe in recipes {
            match self.store.insert_recipe(recipe).await {
                Ok(()) => inserted += 1,
                // Already present (an enabled recipe of that name exists) —
                // idempotent, not an error.
                Err(RecipeError::Conflict(_)) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(inserted)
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
        let recipe = HarnessRecipe {
            // Server-assigned; the caller's id field is ignored (clients
            // never assert server-assigned identity).
            id: RecipeId(Uuid::new_v4()),
            ..descriptor
        };
        self.store.insert_recipe(&recipe).await?;
        let payload = audit_proto::RecipeRegisteredPayload {
            recipe_id: recipe.id.0.to_string(),
            name: recipe.name.clone(),
            recipe_version: recipe.recipe_version.clone(),
        };
        self.audit
            .append(build_event(payload, None, Some(actor), None, None))
            .await?;
        Ok(recipe.id)
    }

    async fn remove_recipe(&self, id: &RecipeId, actor: SessionId) -> Result<(), RecipeError> {
        let name = self.store.remove_recipe(id).await?;
        let payload = audit_proto::RecipeRemovedPayload {
            recipe_id: id.0.to_string(),
            name,
        };
        self.audit
            .append(build_event(payload, None, Some(actor), None, None))
            .await?;
        Ok(())
    }
}
