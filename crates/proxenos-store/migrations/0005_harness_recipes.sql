-- Migration 0005: harness recipes
--
-- v1.0/phase-4. One table: recipes — the declarative specs for launching an
-- agentic harness in a sandbox (see docs/prds/v1.0/phase-4-harness-recipes.md
-- and the proxenos-recipes crate). Operator-registered through the
-- RecipeManage-gated surface; resolved by recipe_launch (4.3) and read by
-- get_network_policy_for_recipe (the phase-3 tag-60 closure, 4.5).
--
-- Storage shape (the 0004 pool-registry pattern): descriptor_blob holds the
-- FULL prost HarnessRecipeProto and is authoritative — every read decodes
-- (and re-validates) the blob. The duplicated columns (name, enabled) are a
-- denormalized cache used only for WHERE filtering and the uniqueness rule,
-- never as the source of truth; the store writes blob and columns from the
-- same decoded value inside one statement so they cannot drift.
--
-- Uniqueness: a recipe NAME is unique among ENABLED recipes only (the
-- partial unique index below). A disabled recipe keeps its row (forensics,
-- re-enable-by-re-register) without blocking the name's reuse.
--
-- At this migration's commit the table is populated only by tests and the
-- 4.2 registry methods; the IPC surface and capability gate are 4.5, the
-- seeded Claude Code default recipe is 4.6. Schema lands up front so the
-- migration log stays monotonic, matching 0003/0004.
--
-- All timestamps are RFC 3339 with the 'Z' suffix, matching audit_entries.

CREATE TABLE recipes (
    id              TEXT PRIMARY KEY NOT NULL,      -- RecipeId UUID (server-assigned)
    name            TEXT NOT NULL,                  -- mirror of the blob; the operator-facing key
    enabled         INTEGER NOT NULL DEFAULT 1,     -- mirror of the blob (operator toggle)
    descriptor_blob BLOB NOT NULL,                  -- full HarnessRecipeProto (authoritative)
    created_at      TEXT NOT NULL,                  -- RFC 3339 'Z'
    updated_at      TEXT NOT NULL
);
CREATE INDEX idx_recipes_enabled ON recipes(enabled);
CREATE UNIQUE INDEX idx_recipes_name_enabled ON recipes(name) WHERE enabled = 1;
