-- Migration 0001: initial schema (squash of pre-0.0.2 migrations).
--
-- Pre-release schema squash. Prior to workspace version 0.0.2 the
-- schema lived across four migrations (identity_core, audit_log,
-- capabilities, credentials) shipped one per phase. With Phase 3
-- closing the broker subsystem and bumping the workspace to 0.0.2,
-- we squashed them into a single migration while there was still no
-- production state.db to migrate. Going forward, the append-only
-- invariant resets here: future schema changes ship as new
-- migrations on top of `0001_initial.sql`.
--
-- Sections (in CREATE order):
--   1. identity core (users, auth_methods, sessions, roles,
--      role_bindings, role seed)
--   2. audit log (audit_entries + genesis row)
--   3. capabilities (capability_templates, capabilities)
--   4. credentials (credentials, credential_handles)
--
-- Forward-declared columns:
--   - sessions.sandbox_id (Phase 4)
--   - audit_entries.actor_task (Phase 5), .actor_sandbox (Phase 4)
--   - capabilities.bound_to_task (FK in Phase 5)
--   - credential_handles.granted_to_task (FK in Phase 5)
--
-- =============================================================================
-- 1. Identity core
-- =============================================================================

CREATE TABLE users (
    id              TEXT PRIMARY KEY NOT NULL,           -- UUID v4
    handle          TEXT NOT NULL UNIQUE,
    display_name    TEXT NOT NULL,
    status          TEXT NOT NULL DEFAULT 'active',      -- 'active' | 'suspended' | 'deleted'
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL
);

CREATE INDEX idx_users_handle ON users(handle);

CREATE TABLE auth_methods (
    id              TEXT PRIMARY KEY NOT NULL,           -- UUID v4
    user_id         TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind            TEXT NOT NULL,                       -- 'local_os' | (future variants)
    parameters      TEXT NOT NULL,                       -- JSON blob, kind-specific (canonical BTreeMap form)
    created_at      TEXT NOT NULL,
    last_used_at    TEXT,
    UNIQUE(kind, parameters)
);

CREATE INDEX idx_auth_methods_user ON auth_methods(user_id);

CREATE TABLE sessions (
    id              TEXT PRIMARY KEY NOT NULL,           -- UUID v4
    user_id         TEXT NOT NULL REFERENCES users(id),
    auth_method_id  TEXT NOT NULL REFERENCES auth_methods(id),
    client_name     TEXT NOT NULL,
    client_version  TEXT NOT NULL,
    client_host     TEXT NOT NULL,
    sandbox_id      TEXT,                                -- nullable; populated by Phase 4 when applicable
    opened_at       TEXT NOT NULL,
    expires_at      TEXT NOT NULL,
    closed_at       TEXT,
    close_reason    TEXT
);

CREATE INDEX idx_sessions_user ON sessions(user_id);
CREATE INDEX idx_sessions_active ON sessions(closed_at) WHERE closed_at IS NULL;
CREATE INDEX idx_sessions_sandbox ON sessions(sandbox_id) WHERE sandbox_id IS NOT NULL;

CREATE TABLE roles (
    id              TEXT PRIMARY KEY NOT NULL,           -- 'owner', 'operator', etc.
    name            TEXT NOT NULL,
    description     TEXT NOT NULL
);

CREATE TABLE role_bindings (
    id              TEXT PRIMARY KEY NOT NULL,           -- UUID v4
    user_id         TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role_id         TEXT NOT NULL REFERENCES roles(id),
    scope           TEXT NOT NULL DEFAULT '/**',         -- namespace path glob (interpretation deferred to capabilities)
    granted_by      TEXT REFERENCES users(id),
    granted_at      TEXT NOT NULL,
    expires_at      TEXT,
    UNIQUE(user_id, role_id, scope)
);

CREATE INDEX idx_role_bindings_user ON role_bindings(user_id);

INSERT INTO roles (id, name, description) VALUES
    ('owner',
     'Owner',
     'Full authority over this daemon''s users, capabilities, credentials, sandboxes, tasks, and memory.'),
    ('operator',
     'Operator',
     'Can create and manage tasks but cannot issue capabilities or manage credentials.'),
    ('observer',
     'Observer',
     'Read-only access to tasks and audit log.'),
    ('agent_admin',
     'Agent Admin',
     'Reserved for hierarchical multi-model orchestration; holds the capabilities needed to spawn and delegate to executor sub-agents. Not granted by default in v1.');

-- =============================================================================
-- 2. Audit log
-- =============================================================================
--
-- Hash-chained audit log. The genesis row's timestamp and entry_hash
-- are canonical values pinned by solenoid-audit:
--   timestamp  == solenoid_audit::GENESIS_TIMESTAMP  ('1970-01-01T00:00:00Z')
--   entry_hash == solenoid_audit::GENESIS_HASH       (SHA-256 of the row
--                                                     under the hash format
--                                                     in solenoid-audit/src/hash.rs)
-- SqliteAuditLog::open asserts the const-vs-literal equivalence at
-- startup; the test `genesis_hash_matches_computation` enforces it
-- at build time.

CREATE TABLE audit_entries (
    id              TEXT PRIMARY KEY NOT NULL,           -- UUID v7
    sequence        INTEGER NOT NULL,                    -- monotonic, used for ordering
    timestamp       TEXT NOT NULL,                       -- RFC 3339, Z suffix
    event_kind      TEXT NOT NULL,                       -- 'session.opened', etc.
    actor_user      TEXT REFERENCES users(id),
    actor_session   TEXT REFERENCES sessions(id),
    actor_task      TEXT,                                -- task ID, FK added in Phase 5
    actor_sandbox   TEXT,                                -- sandbox ID, FK added in Phase 4
    payload         BLOB NOT NULL,                       -- protobuf-encoded event-specific data
    prev_hash       BLOB NOT NULL,                       -- 32 bytes
    entry_hash      BLOB NOT NULL,                       -- 32 bytes
    UNIQUE(sequence)
);

CREATE INDEX idx_audit_user     ON audit_entries(actor_user);
CREATE INDEX idx_audit_session  ON audit_entries(actor_session);
CREATE INDEX idx_audit_task     ON audit_entries(actor_task);
CREATE INDEX idx_audit_sandbox  ON audit_entries(actor_sandbox);
CREATE INDEX idx_audit_kind     ON audit_entries(event_kind);
CREATE INDEX idx_audit_sequence ON audit_entries(sequence);

-- Genesis row. Do not edit these literals; they are canonical, match
-- solenoid-audit's GENESIS_TIMESTAMP and GENESIS_HASH constants, and
-- are verified at daemon startup.
INSERT INTO audit_entries (id, sequence, timestamp, event_kind, payload, prev_hash, entry_hash)
VALUES (
    '00000000-0000-7000-8000-000000000000',
    0,
    '1970-01-01T00:00:00Z',
    'genesis',
    X'',
    X'0000000000000000000000000000000000000000000000000000000000000000',
    X'1b6bc217c9ba1cc112cb50cb9f8366d84c7b54e8e8046fc353a47ff2d99bc98b'
);

-- =============================================================================
-- 3. Capabilities
-- =============================================================================
--
-- capability_templates -- role-bound, parameter-free descriptions
-- instantiated into concrete capabilities at session/task creation.
-- Idempotently seeded at daemon startup.
--
-- capabilities -- the grant rows the engine checks against. Bound to
-- a session, task, or user (mutually exclusive between session and
-- task; the CHECK constraint enforces it). `parent_id` is the
-- attenuation parent; revocation cascades along this edge via the
-- engine's recursive CTE.
--
-- `introduced_in_version` is a semver string (e.g. "0.0.1" for
-- pre-0.0.2 templates, "0.0.2" for templates added in workspace
-- version 0.0.2). Replaces the pre-0.0.2 `introduced_in_phase`
-- INTEGER column, which leaked dev-internal phase semantics into
-- the schema.

CREATE TABLE capability_templates (
    id                      TEXT PRIMARY KEY NOT NULL,    -- UUID v4
    role_id                 TEXT NOT NULL REFERENCES roles(id) ON DELETE CASCADE,
    grant_kind              TEXT NOT NULL,                -- discriminant, e.g. 'system_metadata'
    grant_payload           BLOB NOT NULL,                -- prost-encoded CapabilityGrantProto
    binding_kind            TEXT NOT NULL,                -- 'session' | 'task' | 'user'
    label_prefix            TEXT NOT NULL,
    introduced_in_version   TEXT NOT NULL,                -- semver string (workspace version that introduced this template)
    created_at              TEXT NOT NULL                 -- RFC 3339 with 'Z'
);

CREATE INDEX idx_templates_role ON capability_templates(role_id);
CREATE INDEX idx_templates_kind ON capability_templates(grant_kind);

CREATE TABLE capabilities (
    id                  TEXT PRIMARY KEY NOT NULL,        -- UUID v4
    parent_id           TEXT REFERENCES capabilities(id), -- attenuation edge
    grant_kind          TEXT NOT NULL,                    -- discriminant of CapabilityGrant
    grant_payload       BLOB NOT NULL,                    -- prost-encoded CapabilityGrantProto
    owner_user          TEXT NOT NULL REFERENCES users(id),
    bound_to_task       TEXT,                             -- FK to tasks(id) added in Phase 5
    bound_to_session    TEXT REFERENCES sessions(id),
    issued_by_session   TEXT NOT NULL REFERENCES sessions(id),
    issued_at           TEXT NOT NULL,                    -- RFC 3339 with 'Z'
    expires_at          TEXT,
    revoked_at          TEXT,
    revoke_reason       TEXT,
    label               TEXT NOT NULL,

    CHECK ((bound_to_task IS NULL) OR (bound_to_session IS NULL))
);

CREATE INDEX idx_capabilities_owner ON capabilities(owner_user);
CREATE INDEX idx_capabilities_session ON capabilities(bound_to_session);
CREATE INDEX idx_capabilities_task ON capabilities(bound_to_task);
CREATE INDEX idx_capabilities_parent ON capabilities(parent_id);
CREATE INDEX idx_capabilities_active ON capabilities(owner_user, revoked_at)
    WHERE revoked_at IS NULL;

-- =============================================================================
-- 4. Credentials
-- =============================================================================
--
-- credentials -- metadata for a single secret. The secret value
-- itself lives in the OS keychain (or memory backend in tests),
-- addressed by the opaque `backend_ref` string the backend returned
-- at enrollment time. This row never holds the bytes.
--
-- credential_handles -- per-task / per-session grants of use. Agents
-- and tasks receive a `HandleId` (the opaque row id) and never see
-- the underlying credential. Each handle carries a pointer to the
-- `CapabilityId` of the `CredentialUse` capability that authorized
-- it; the broker re-validates the capability on every `use_handle`
-- call (catches post-issuance revocation).

CREATE TABLE credentials (
    id              TEXT PRIMARY KEY NOT NULL,            -- UUID v4
    owner_user      TEXT NOT NULL REFERENCES users(id),
    provider        TEXT NOT NULL,                        -- 'github', 'gitlab', 'npm', 'aws', 'ssh', 'generic', ...
    kind            TEXT NOT NULL,                        -- 'api_key', 'oauth_token', 'ssh_private_key', 'username_password', 'generic'
    label           TEXT NOT NULL,
    scopes          TEXT NOT NULL,                        -- JSON array of provider-specific scope strings
    backend_kind    TEXT NOT NULL,                        -- 'keyring' | 'memory' (test only)
    backend_ref     TEXT NOT NULL,                        -- opaque reference returned by the backend's `put`
    created_at      TEXT NOT NULL,                        -- RFC 3339 with 'Z'
    last_used_at    TEXT,
    expires_at      TEXT,
    revoked_at      TEXT,
    revoke_reason   TEXT,

    UNIQUE(owner_user, provider, label)
);

CREATE INDEX idx_credentials_owner ON credentials(owner_user);
CREATE INDEX idx_credentials_provider ON credentials(provider);
CREATE INDEX idx_credentials_active ON credentials(owner_user, revoked_at)
    WHERE revoked_at IS NULL;

CREATE TABLE credential_handles (
    id                       TEXT PRIMARY KEY NOT NULL,   -- UUID v4, opaque to agents
    credential_id            TEXT NOT NULL REFERENCES credentials(id) ON DELETE CASCADE,
    authorizing_capability   TEXT NOT NULL REFERENCES capabilities(id),
    granted_to_session       TEXT REFERENCES sessions(id),
    granted_to_task          TEXT,                        -- FK to tasks(id) added in Phase 5
    granted_by_session       TEXT NOT NULL REFERENCES sessions(id),
    allowed_operations       TEXT NOT NULL,               -- JSON array of CredentialOperation kind strings
    use_count_limit          INTEGER,                     -- NULL means unlimited
    use_count                INTEGER NOT NULL DEFAULT 0,
    granted_at               TEXT NOT NULL,
    expires_at               TEXT NOT NULL,
    revoked_at               TEXT,
    revoke_reason            TEXT,

    CHECK ((granted_to_session IS NULL) OR (granted_to_task IS NULL))
);

CREATE INDEX idx_handles_credential ON credential_handles(credential_id);
CREATE INDEX idx_handles_task ON credential_handles(granted_to_task);
CREATE INDEX idx_handles_session ON credential_handles(granted_to_session);
CREATE INDEX idx_handles_capability ON credential_handles(authorizing_capability);
CREATE INDEX idx_handles_active ON credential_handles(revoked_at, expires_at)
    WHERE revoked_at IS NULL;
