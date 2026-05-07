-- Migration 0002: sandboxes and WASM modules.
--
-- Phase 4 adds two new tables (`sandboxes`, `wasm_modules`) and
-- promotes two forward-declared columns to FK constraints:
--
--   * sessions.sandbox_id → sandboxes(id)
--   * audit_entries.actor_sandbox → sandboxes(id)
--
-- SQLite cannot ALTER an existing column to add a FK; the standard
-- recipe is recreate-and-copy. `INSERT INTO ... SELECT *` preserves
-- every column's bytes verbatim, including the audit-chain genesis
-- row's hash blobs. The startup check in
-- `solenoid_audit::SqliteAuditLog::open` (`genesis_hash_matches_computation`
-- at build time) re-verifies the genesis row's hash on the
-- post-migration table and fires loudly if recreate corrupted
-- anything.
--
-- The PRD also lists Phase 4 capability templates (SandboxLifecycle,
-- WasmModuleManage, WasmModuleExec) as INSERTs in the migration text.
-- We do NOT seed them here; templates are seeded by code via
-- `CapabilityEngineImpl::seed_default_templates(default_templates())`
-- per the established Phase 2 pattern. Adding the new templates to
-- `default_templates()` lands in milestone 4.7 alongside the
-- registry composition that knows how to bind them.

-- =============================================================================
-- 1. New tables
-- =============================================================================

CREATE TABLE sandboxes (
    id                        TEXT PRIMARY KEY NOT NULL,    -- UUID v4
    kind                      TEXT NOT NULL,                -- 'native_linux' | 'native_macos_vm' | 'wasm_instance'
    name                      TEXT NOT NULL,
    owner_user                TEXT NOT NULL REFERENCES users(id),
    owning_task               TEXT,                          -- FK to tasks(id) added in Phase 5
    created_by_session        TEXT NOT NULL REFERENCES sessions(id),
    authorizing_capability    TEXT NOT NULL REFERENCES capabilities(id),
    spec_payload              BLOB NOT NULL,                 -- prost-encoded SandboxSpecProto (only handle_ids, never secret values)
    limits_payload            BLOB NOT NULL,                 -- prost-encoded ResourceLimitsProto
    wasm_module_id            TEXT REFERENCES wasm_modules(id),
    backend_handle            TEXT,                          -- backend-specific (PID for native, instance UUID for WASM)
    effective_cpu_millicores  INTEGER NOT NULL,              -- may differ from requested (macOS rounding to whole cores)
    created_at                TEXT NOT NULL,                 -- RFC 3339 with 'Z'
    terminated_at             TEXT,
    termination_reason        TEXT,                          -- discriminant string from solenoid_sandbox::codec
    label                     TEXT NOT NULL
);

CREATE INDEX idx_sandboxes_owner  ON sandboxes(owner_user);
CREATE INDEX idx_sandboxes_task   ON sandboxes(owning_task);
CREATE INDEX idx_sandboxes_active ON sandboxes(terminated_at) WHERE terminated_at IS NULL;
CREATE INDEX idx_sandboxes_kind   ON sandboxes(kind);

CREATE TABLE wasm_modules (
    id                 TEXT PRIMARY KEY NOT NULL,            -- UUID v4
    owner_user         TEXT NOT NULL REFERENCES users(id),
    name               TEXT NOT NULL,
    bytes_hash         BLOB NOT NULL,                        -- SHA-256 of the module bytes (32 bytes)
    bytes_size         INTEGER NOT NULL,
    features_payload   BLOB NOT NULL,                        -- prost-encoded WasiFeaturesProto
    imports_summary    TEXT NOT NULL,                        -- JSON array of imports declared by the module
    exports_summary    TEXT NOT NULL,                        -- JSON array of exports
    loaded_by_session  TEXT NOT NULL REFERENCES sessions(id),
    loaded_at          TEXT NOT NULL,                        -- RFC 3339 with 'Z'
    unloaded_at        TEXT,

    UNIQUE(owner_user, name)
);

CREATE INDEX idx_modules_owner  ON wasm_modules(owner_user);
CREATE INDEX idx_modules_active ON wasm_modules(unloaded_at) WHERE unloaded_at IS NULL;

-- =============================================================================
-- 2. Recreate-and-copy: sessions, to add FK on sandbox_id
-- =============================================================================
--
-- The new table has the FK; data copies verbatim; indexes are
-- recreated post-rename in the same order they were declared in
-- 0001 to keep query plans stable.

CREATE TABLE sessions_new (
    id              TEXT PRIMARY KEY NOT NULL,
    user_id         TEXT NOT NULL REFERENCES users(id),
    auth_method_id  TEXT NOT NULL REFERENCES auth_methods(id),
    client_name     TEXT NOT NULL,
    client_version  TEXT NOT NULL,
    client_host     TEXT NOT NULL,
    sandbox_id      TEXT REFERENCES sandboxes(id),
    opened_at       TEXT NOT NULL,
    expires_at      TEXT NOT NULL,
    closed_at       TEXT,
    close_reason    TEXT
);

INSERT INTO sessions_new
    SELECT id, user_id, auth_method_id, client_name, client_version,
           client_host, sandbox_id, opened_at, expires_at, closed_at, close_reason
    FROM sessions;
DROP TABLE sessions;
ALTER TABLE sessions_new RENAME TO sessions;

CREATE INDEX idx_sessions_user    ON sessions(user_id);
CREATE INDEX idx_sessions_active  ON sessions(closed_at)  WHERE closed_at IS NULL;
CREATE INDEX idx_sessions_sandbox ON sessions(sandbox_id) WHERE sandbox_id IS NOT NULL;

-- =============================================================================
-- 3. Recreate-and-copy: audit_entries, to add FK on actor_sandbox
-- =============================================================================
--
-- The genesis row (sequence=0) and any subsequent rows are copied
-- byte-exact; entry_hash blobs are preserved verbatim. The startup
-- check in `SqliteAuditLog::open` re-verifies the chain on the
-- post-rename table.

CREATE TABLE audit_entries_new (
    id              TEXT PRIMARY KEY NOT NULL,
    sequence        INTEGER NOT NULL,
    timestamp       TEXT NOT NULL,
    event_kind      TEXT NOT NULL,
    actor_user      TEXT REFERENCES users(id),
    actor_session   TEXT REFERENCES sessions(id),
    actor_task      TEXT,                                    -- FK still deferred to Phase 5
    actor_sandbox   TEXT REFERENCES sandboxes(id),
    payload         BLOB NOT NULL,
    prev_hash       BLOB NOT NULL,
    entry_hash      BLOB NOT NULL,
    UNIQUE(sequence)
);

INSERT INTO audit_entries_new
    SELECT id, sequence, timestamp, event_kind, actor_user, actor_session,
           actor_task, actor_sandbox, payload, prev_hash, entry_hash
    FROM audit_entries;
DROP TABLE audit_entries;
ALTER TABLE audit_entries_new RENAME TO audit_entries;

CREATE INDEX idx_audit_user     ON audit_entries(actor_user);
CREATE INDEX idx_audit_session  ON audit_entries(actor_session);
CREATE INDEX idx_audit_task     ON audit_entries(actor_task);
CREATE INDEX idx_audit_sandbox  ON audit_entries(actor_sandbox);
CREATE INDEX idx_audit_kind     ON audit_entries(event_kind);
CREATE INDEX idx_audit_sequence ON audit_entries(sequence);
