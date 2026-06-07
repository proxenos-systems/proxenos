-- Migration 0004: pool registry
--
-- v1.0/phase-1. Per Amendment 07 the flat (host × model × backend) pool
-- splits into backend_instances (operator config; owns the facts shared
-- across every model a backend serves) and pools (probe-derived; owns one
-- model-variant's per-model state), with capability class in a separate
-- model-keyed override table.
--
-- Storage shape: descriptor_blob holds the FULL prost message
-- (BackendInstanceProto / PoolProto) and is authoritative. The duplicated
-- columns are a denormalized cache used only for WHERE/JOIN filtering, never
-- as the source of truth; the registry keeps the advisory-mirror columns
-- (reachability / residency / enabled) in sync with the blob inside one
-- transaction.
--
-- At this migration's commit the tables are populated only by tests and the
-- 1.3 registry methods. The probe that drives pool discovery is v1.0/phase-2; the
-- IPC surface and capability gate are 1.5. Schema lands up front so the
-- migration log stays monotonic, matching 0003.
--
-- FK rationale:
--   pools.backend_instance_id -> backend_instances(id) ON DELETE CASCADE:
--     remove_backend cascades pool removal.
--   model_class_overrides.set_by_session -> sessions(id): provenance only,
--     reserved. v1.3 writes NULL — the canonical "who set this override" is the
--     pool.override_set audit event's actor_session (the hash-chained audit log
--     is the canonical record, as for network_connections in 0003); a later
--     milestone may populate this column for in-table queryability. Sessions
--     are not row-deleted, so no cascade (matches the capabilities / sandboxes
--     FKs in 0002).
--
-- All timestamps are RFC 3339 with the 'Z' suffix, matching the
-- audit_entries.timestamp and sandboxes.created_at columns.

-- =============================================================================
-- 1. backend_instances — operator-configured, durable, per node
-- =============================================================================
CREATE TABLE backend_instances (
    id              TEXT PRIMARY KEY NOT NULL,                    -- BackendInstanceId UUID
    node_id         TEXT NOT NULL,                                -- 'local' in v1; filter/index (mesh-future)
    reachability    TEXT NOT NULL DEFAULT 'unreachable',          -- advisory mirror of the blob; filters the routable JOIN
    descriptor_blob BLOB NOT NULL,                                -- full BackendInstanceProto (authoritative): kind, paging_policy, endpoint_url, memory_ceiling, concurrency_budget/profile, batch_behavior, sovereignty_default, trust_class_isolation, backend_management, last_probed_at, backend_version
    created_at      TEXT NOT NULL,                                -- RFC 3339 'Z'
    updated_at      TEXT NOT NULL
);
CREATE INDEX idx_backend_instances_node  ON backend_instances(node_id);
CREATE INDEX idx_backend_instances_reach ON backend_instances(reachability);

-- =============================================================================
-- 2. pools — probe-derived, per (backend × model-variant × serving-variant)
-- =============================================================================
CREATE TABLE pools (
    id                  TEXT PRIMARY KEY NOT NULL,                            -- PoolId UUID (synthetic; the natural tuple is the UNIQUE below)
    backend_instance_id TEXT NOT NULL REFERENCES backend_instances(id) ON DELETE CASCADE,
    node_id             TEXT NOT NULL,                                        -- denormalized from backend for the routing query
    model_variant_id    TEXT NOT NULL,                                        -- backend-reported model id
    serving_variant     TEXT NOT NULL DEFAULT '',                             -- '' = plain (NOT NULL so it participates in UNIQUE; see design-note 1)
    residency           TEXT NOT NULL DEFAULT 'not_served',                   -- advisory mirror of the blob
    enabled             INTEGER NOT NULL DEFAULT 1,                           -- operator mirror of the blob (third orthogonal axis)
    descriptor_blob     BLOB NOT NULL,                                        -- full PoolProto (authoritative): model_facts, acceleration, cost_vector, effective_throughput, last_probed_at, + residency/enabled/serving_variant
    created_at          TEXT NOT NULL,
    updated_at          TEXT NOT NULL,
    UNIQUE (backend_instance_id, model_variant_id, serving_variant)
);
CREATE INDEX idx_pools_backend  ON pools(backend_instance_id);
CREATE INDEX idx_pools_node     ON pools(node_id);
CREATE INDEX idx_pools_model    ON pools(model_variant_id);
CREATE INDEX idx_pools_routable ON pools(enabled, residency);                 -- routing hot-query prefilter

-- =============================================================================
-- 3. model_class_overrides — the thin, flexible capability-class layer
-- =============================================================================
-- Operator-editable model -> capability-class mapping, precedence over
-- v1.0/phase-6's facts->class default. Reclassifying edits this table; it never
-- rewrites pool rows. Keyed by model id (not pool id) so the label follows the
-- model across pools/backends. Unclassified = row absence (-> conservative
-- default, owned by v1.0/phase-6). capability_class is one of the append-only
-- discriminants in crates/proxenos-pools/src/types.rs::capability_class_str
-- ('small' | 'mid' | 'large' | 'frontier'); no CHECK constraint, matching the
-- handle.use_denied / NETWORK_DENIAL_REASONS precedent.
CREATE TABLE model_class_overrides (
    model_variant_id  TEXT PRIMARY KEY NOT NULL,
    capability_class  TEXT NOT NULL,                              -- 'small'|'mid'|'large'|'frontier'
    set_by_session    TEXT REFERENCES sessions(id),               -- reserved; NULL in v1.3 (provenance via the audit event)
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL
);
