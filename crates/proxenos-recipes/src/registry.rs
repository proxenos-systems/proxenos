// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The [`RecipeRegistry`] trait — the durable surface the recipe management
//! RPCs (4.5) and `recipe_launch` (4.3) drive (v1.0/phase-4 milestone 4.2).
//!
//! Two method groups: **read** (launch resolution, tag-60, management
//! observability) and **management** (operator-initiated; 4.5's kernel
//! dispatch gates everything — reads included — on `RecipeManage` and passes
//! the acting `actor` for audit attribution — the trait itself is
//! capability-unaware, the `PoolRegistry` precedent).

use crate::error::RecipeError;
use crate::types::HarnessRecipe;
use async_trait::async_trait;
use proxenos_types::{RecipeId, SessionId};

/// The recipe registry: the declarative harness-launch specs the daemon
/// stores, resolves, and manages.
///
/// Like the pool registry, this is **global system infrastructure**, not
/// per-user state — there is no owner-scoping, and 4.5 gates every RPC
/// (reads included) on `RecipeManage`.
#[async_trait]
pub trait RecipeRegistry: Send + Sync {
    // ---- READ (recipe_launch resolution, tag-60, management observability) --

    /// Fetch a recipe by id.
    async fn get_recipe(&self, id: &RecipeId) -> Result<Option<HarnessRecipe>, RecipeError>;

    /// All recipes; `include_disabled = false` excludes operator-disabled
    /// recipes.
    async fn list_recipes(&self, include_disabled: bool)
    -> Result<Vec<HarnessRecipe>, RecipeError>;

    /// Every recipe's NAME, disabled ones included, without decoding the
    /// descriptors — the managed harness folder's case-collision scan
    /// (release-readiness `future/0141` B-lite) needs only names.
    async fn list_recipe_names(&self) -> Result<Vec<String>, RecipeError>;

    // ---- MANAGEMENT (4.5 gates on RecipeManage; the impl records `actor`) ----

    /// Register a recipe, returning its **server-assigned** id — the
    /// `descriptor.id` field is ignored and replaced (clients never assert
    /// server-assigned identity; the `BackendConfig` precedent). The
    /// descriptor is validated; an enabled recipe whose `name` collides
    /// with an existing enabled recipe is a [`RecipeError::Conflict`].
    /// Emits `recipe.registered`.
    async fn register_recipe(
        &self,
        descriptor: HarnessRecipe,
        actor: SessionId,
    ) -> Result<RecipeId, RecipeError>;

    /// Update the recipe `descriptor.id` names IN PLACE (release-readiness
    /// T13, `future/0268`): the id is kept and the descriptor replaced, only
    /// while the stored bytes still hash to `expected_content_hash` (the
    /// revision the caller loaded), else [`RecipeError::Stale`] with nothing
    /// written. Runs the register door's validation and writer rules. A
    /// descriptor byte-equal to the stored one writes nothing and emits
    /// nothing; any other update emits `recipe.updated`, the diff. Returns
    /// the (new) content hash. [`RecipeError::NotFound`] if no such recipe.
    async fn update_recipe(
        &self,
        descriptor: HarnessRecipe,
        expected_content_hash: &str,
        actor: SessionId,
    ) -> Result<String, RecipeError>;

    /// Remove a recipe. Emits `recipe.removed`. [`RecipeError::NotFound`]
    /// if no such recipe exists. The delete is a compare-and-swap on the
    /// bytes read for it: a change in between is [`RecipeError::Stale`].
    async fn remove_recipe(&self, id: &RecipeId, actor: SessionId) -> Result<(), RecipeError>;
}
