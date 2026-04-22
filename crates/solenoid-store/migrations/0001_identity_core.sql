-- Migration 0001: identity core.
--
-- Creates the tables Phase 1's identity model needs: users, auth methods,
-- sessions, roles, role bindings. Forward-declares `sessions.sandbox_id`
-- as nullable so Phase 4 can populate it without an ALTER TABLE.
--
-- Seeds the four standard roles (owner, operator, observer, agent_admin).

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
    scope           TEXT NOT NULL DEFAULT '/**',         -- namespace path glob (interpretation deferred to Phase 2)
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
