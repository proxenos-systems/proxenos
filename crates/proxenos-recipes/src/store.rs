// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! SQLite persistence for the harness-recipe registry (v1.0/phase-4
//! milestone 4.2).
//!
//! `RecipeStore` is a thin wrapper around the shared `proxenos_store::Store`
//! pool — it holds no state of its own and is unaware of capabilities and
//! the audit log. [`crate::registry_impl::SqliteRecipeRegistry`] composes it
//! with an `Arc<dyn AuditLog>` to add audit emission and actor attribution
//! (the `PoolStore` / `SqlitePoolRegistry` split).
//!
//! **Storage shape.** Each row stores the FULL prost `HarnessRecipeProto`
//! in `descriptor_blob` — the authoritative value, decoded (and
//! re-validated) on every read. The duplicated columns (`name`, `enabled`)
//! are a denormalized cache used only for `WHERE` filtering and the
//! enabled-name uniqueness rule (the partial unique index in migration
//! `0005`); blob and columns are written from the same descriptor in one
//! statement so they cannot drift.

use crate::codec::{decode_recipe, encode_recipe};
use crate::error::RecipeError;
use crate::types::HarnessRecipe;
use proxenos_types::RecipeId;
use sqlx::SqlitePool;

/// SQLite-backed persistence for the recipe registry. Public to the crate;
/// the `SqliteRecipeRegistry` in `registry_impl.rs` owns access (other
/// crates go through the registry).
pub struct RecipeStore {
    pool: SqlitePool,
}

/// What a reseed (`RecipeStore::reseed_if_unmodified`, surfaced as
/// [`SqliteRecipeRegistry::reseed_recipes`]) found and did — reported (not
/// audited) so the daemon can log what a seed-flip generation actually
/// touched per recipe.
///
/// [`SqliteRecipeRegistry::reseed_recipes`]: crate::SqliteRecipeRegistry::reseed_recipes
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReseedOutcome {
    /// The row matched the prior default exactly and was replaced in place.
    Replaced,
    /// The row already carries the new shape — nothing to do (the
    /// fresh-install case: an earlier generation seeded the new builders).
    AlreadyNew,
    /// The row differs from the new shape AND every known prior shape:
    /// operator-modified, left alone.
    Skipped,
    /// No row with that id: operator-removed (or never seeded) — a reseed
    /// never resurrects.
    Absent,
}

impl RecipeStore {
    /// Construct a store over `pool`, which must come from
    /// `proxenos_store::Store::open` (so migration `0005` has been applied).
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    // ---- reads --------------------------------------------------------------

    /// Fetch a recipe by id (decoding — and thereby re-validating — its
    /// descriptor blob). `None` if the row does not exist.
    pub async fn get_recipe(&self, id: &RecipeId) -> Result<Option<HarnessRecipe>, RecipeError> {
        let row: Option<(Vec<u8>,)> =
            sqlx::query_as("SELECT descriptor_blob FROM recipes WHERE id = ?")
                .bind(id.0.to_string())
                .fetch_optional(&self.pool)
                .await?;
        row.map(|(b,)| decode_recipe(&b)).transpose()
    }

    /// All recipes. `include_disabled = false` excludes operator-disabled
    /// recipes.
    pub async fn list_recipes(
        &self,
        include_disabled: bool,
    ) -> Result<Vec<HarnessRecipe>, RecipeError> {
        let sql = if include_disabled {
            "SELECT descriptor_blob FROM recipes ORDER BY created_at"
        } else {
            "SELECT descriptor_blob FROM recipes WHERE enabled = 1 ORDER BY created_at"
        };
        let rows: Vec<(Vec<u8>,)> = sqlx::query_as(sql).fetch_all(&self.pool).await?;
        rows.into_iter().map(|(b,)| decode_recipe(&b)).collect()
    }

    // ---- writes -------------------------------------------------------------

    /// Persist a freshly-assembled recipe (the caller — the registry —
    /// assigns the id). Encoding validates the descriptor; the migration's
    /// partial unique index rejects a duplicate enabled name as
    /// [`RecipeError::Conflict`].
    ///
    /// gortyn/5.1 P5-1a: a WRITER door for the fleet-seat shape rule —
    /// registration (CLI and app) and default seeding all land here. The
    /// rule is deliberately not in `validate()`, which decode runs too: a
    /// stored pre-rule row must keep decoding and listing, refused only
    /// where it would be used.
    pub async fn insert_recipe(&self, r: &HarnessRecipe) -> Result<(), RecipeError> {
        r.network_policy.check_mesh_shape()?;
        // The guest-path rules' writer door, by the same reasoning.
        r.check_guest_mount_paths()?;
        let blob = encode_recipe(r)?;
        let now = now_ts()?;
        sqlx::query(
            "INSERT INTO recipes (id, name, enabled, descriptor_blob, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(r.id.0.to_string())
        .bind(&r.name)
        .bind(r.enabled)
        .bind(&blob)
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await
        .map_err(|e| map_unique(e, "an enabled recipe with this name already exists"))?;
        Ok(())
    }

    /// Replace a seeded default IFF the stored row still matches one of the
    /// prior default's KNOWN shapes exactly (byzantion/8.3 — the seed-flip
    /// primitive). `expected_olds` carries one entry per historical builder
    /// output a stock install may hold (an in-place builder amendment under
    /// an existing sentinel — e.g. the v1.0/8.6 `/work`→`/harness` rename —
    /// creates a second shape); addressed BY ID (the seeded defaults carry
    /// stable hardcoded UUIDs); update-only, never an insert:
    ///
    /// - row == any of `expected_olds` → replaced with `new` (same id +
    ///   `created_at`, `updated_at` bumped);
    /// - row == `new` already → no-op (a fresh install whose earlier seed
    ///   generation used the new builders);
    /// - row differs from all shapes → operator-modified, left alone;
    /// - row absent → operator-removed (or never seeded), never resurrected.
    ///
    /// The decoded-struct comparison covers the whole descriptor including
    /// `enabled` — a disabled seed counts as operator-modified and is skipped.
    pub async fn reseed_if_unmodified(
        &self,
        expected_olds: &[HarnessRecipe],
        new: &HarnessRecipe,
    ) -> Result<ReseedOutcome, RecipeError> {
        // A hard check, not a debug_assert: comparing one row and updating
        // another would corrupt a different recipe in a release build.
        if expected_olds.iter().any(|old| old.id != new.id) {
            return Err(RecipeError::InvalidDescriptor(
                "a reseed pair must carry one recipe id across every shape",
            ));
        }
        let Some(current) = self.get_recipe(&new.id).await? else {
            return Ok(ReseedOutcome::Absent);
        };
        if current == *new {
            return Ok(ReseedOutcome::AlreadyNew);
        }
        if !expected_olds.contains(&current) {
            return Ok(ReseedOutcome::Skipped);
        }
        // The shape rule's other writer door (P5-1a): the new shape is
        // checked before it replaces anything.
        new.network_policy.check_mesh_shape()?;
        new.check_guest_mount_paths()?;
        let blob = encode_recipe(new)?;
        let now = now_ts()?;
        sqlx::query(
            "UPDATE recipes SET name = ?, enabled = ?, descriptor_blob = ?, updated_at = ? \
             WHERE id = ?",
        )
        .bind(&new.name)
        .bind(new.enabled)
        .bind(&blob)
        .bind(&now)
        .bind(new.id.0.to_string())
        .execute(&self.pool)
        .await
        .map_err(|e| map_unique(e, "an enabled recipe with this name already exists"))?;
        Ok(ReseedOutcome::Replaced)
    }

    /// Delete a recipe, returning its name for the `recipe.removed` audit
    /// payload. [`RecipeError::NotFound`] if the row does not exist.
    pub async fn remove_recipe(&self, id: &RecipeId) -> Result<String, RecipeError> {
        let row: Option<(String,)> =
            sqlx::query_as("DELETE FROM recipes WHERE id = ? RETURNING name")
                .bind(id.0.to_string())
                .fetch_optional(&self.pool)
                .await?;
        row.map(|(name,)| name)
            .ok_or(RecipeError::NotFound("recipe"))
    }
}

/// Map a SQLite `UNIQUE`-constraint violation to a typed
/// [`RecipeError::Conflict`]; any other database error stays a
/// [`RecipeError::Storage`]. (The recipe id is a server-assigned v4 UUID, so
/// the only realistic unique violation is the enabled-name index.)
fn map_unique(e: sqlx::Error, ctx: &'static str) -> RecipeError {
    if proxenos_store::is_unique_violation(&e) {
        RecipeError::Conflict(ctx)
    } else {
        RecipeError::Storage(e)
    }
}

/// The current instant as an RFC 3339 `Z` string (the `created_at` /
/// `updated_at` bookkeeping columns; the audit hash commits to its own
/// timestamp separately).
fn now_ts() -> Result<String, RecipeError> {
    proxenos_store::now_rfc3339()
        .map_err(|_| RecipeError::InvalidEncoding("timestamp format failed"))
}
