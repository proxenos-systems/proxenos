-- Migration 0004: credential broker.
--
-- Creates the two tables Phase 3's broker persists:
--   * credentials -- metadata for a single secret. The secret value
--     itself lives in the OS keychain (or memory backend in tests),
--     addressed by the opaque `backend_ref` string the backend
--     returned at enrollment time. This row never holds the bytes.
--   * credential_handles -- per-task / per-session grants of use.
--     Agents and tasks receive a `HandleId` (the opaque row id) and
--     never see the underlying credential. Each handle carries a
--     pointer to the `CapabilityId` of the `CredentialUse` capability
--     that authorized it; the broker re-validates the capability on
--     every `use_handle` call (catches post-issuance revocation).
--
-- Both tables sit under the existing `users` and `sessions` rows;
-- `granted_to_task` is forward-declared (no FK to a `tasks` table —
-- Phase 5 introduces `tasks` and adds the FK in lockstep, mirroring
-- the same pattern as `capabilities.bound_to_task`).
--
-- Append-only per CLAUDE.md's normative invariant. Future schema
-- changes ship as additional migrations; this file is frozen at
-- Phase 3 ship.

CREATE TABLE credentials (
    id              TEXT PRIMARY KEY NOT NULL,           -- UUID v4
    owner_user      TEXT NOT NULL REFERENCES users(id),
    provider        TEXT NOT NULL,                       -- 'github', 'gitlab', 'npm', 'aws', 'ssh', 'generic', ...
    kind            TEXT NOT NULL,                       -- 'api_key', 'oauth_token', 'ssh_private_key', 'username_password', 'generic'
    label           TEXT NOT NULL,
    scopes          TEXT NOT NULL,                       -- JSON array of provider-specific scope strings
    backend_kind    TEXT NOT NULL,                       -- 'keyring' | 'memory' (test only)
    backend_ref     TEXT NOT NULL,                       -- opaque reference returned by the backend's `put`
    created_at      TEXT NOT NULL,                       -- RFC 3339 with 'Z'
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
    id                       TEXT PRIMARY KEY NOT NULL,  -- UUID v4, opaque to agents
    credential_id            TEXT NOT NULL REFERENCES credentials(id) ON DELETE CASCADE,
    authorizing_capability   TEXT NOT NULL REFERENCES capabilities(id),
    granted_to_session       TEXT REFERENCES sessions(id),
    granted_to_task          TEXT,                       -- FK to tasks(id) added in Phase 5
    granted_by_session       TEXT NOT NULL REFERENCES sessions(id),
    allowed_operations       TEXT NOT NULL,              -- JSON array of CredentialOperation kind strings
    use_count_limit          INTEGER,                    -- NULL means unlimited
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
