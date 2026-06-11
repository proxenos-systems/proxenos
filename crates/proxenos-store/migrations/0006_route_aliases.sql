-- Migration 0006: route aliases
--
-- v1.0/phase-6 (routing engine + policy). One table: route_aliases — the
-- operator-editable named routing targets (proxenos/small, proxenos/haiku, …)
-- that a client puts in the `model` field. See
-- docs/prds/v1.0/phase-6-routing.md (design-notes decision 2) and the
-- proxenos-routing crate. Operator-registered through the PoolManage-gated
-- surface (6.3); resolved at the head of the routing pipeline (6.2).
--
-- Storage shape (the 0004 model_class_overrides small-store precedent, NOT the
-- 0004/0005 descriptor_blob pattern): a route alias is four scalar fields with
-- no nested structure, so a plain name-keyed table is the right shape — there
-- is no prost message to round-trip and no denormalized cache to keep in sync.
-- The target is split into two columns (target_kind + target_value) rather than
-- a single "class:small"/"model:…" string so each is directly queryable, the
-- way model_class_overrides stores a plain discriminant.
--
-- Idempotency: name is the PRIMARY KEY. The operator-upsert path (6.3) uses
-- ON CONFLICT(name) DO UPDATE; the seed path (proxenos/{small,mid,large,
-- frontier}) uses ON CONFLICT(name) DO NOTHING so re-seeding never clobbers an
-- operator's edit (the recipe-seed idempotency, expressed at the row level).
--
-- At this migration's commit the table is populated only by tests and the 6.1
-- registry methods; the IPC surface, capability gate, and daemon-side seeding
-- (sentinel-gated) are 6.3. Schema lands up front so the migration log stays
-- monotonic, matching 0003/0004/0005.
--
-- All timestamps are RFC 3339 with the 'Z' suffix, matching audit_entries.

CREATE TABLE route_aliases (
    name          TEXT PRIMARY KEY NOT NULL,    -- the string a client puts in `model`
    target_kind   TEXT NOT NULL,                -- 'class' | 'model'
    target_value  TEXT NOT NULL,                -- class discriminant | model_variant_id
    policy        TEXT,                          -- NULL | preset discriminant
    allow_hosted  INTEGER NOT NULL DEFAULT 0,    -- 0 = false (default), 1 = true
    created_at    TEXT NOT NULL,                 -- RFC 3339 'Z'
    updated_at    TEXT NOT NULL
);
