-- Migration 0003: capabilities.
--
-- Creates the two tables Phase 2's capability engine persists:
--   * capability_templates -- role-bound, parameter-free descriptions
--     instantiated into concrete capabilities at session/task creation.
--     Idempotently seeded at daemon startup by Phase 2; Phase 3+ may
--     extend via additional migrations.
--   * capabilities -- the grant rows the engine checks against. Bound
--     to a session, task, or user (mutually exclusive between session
--     and task; the CHECK constraint enforces it). `parent_id` is the
--     attenuation parent; revocation cascades along this edge via the
--     engine's recursive CTE.
--
-- Forward-declares `bound_to_task` without an FK to a `tasks` table;
-- Phase 5 introduces `tasks` and adds the FK in lockstep.

CREATE TABLE capability_templates (
    id                   TEXT PRIMARY KEY NOT NULL,           -- UUID v4
    role_id              TEXT NOT NULL REFERENCES roles(id) ON DELETE CASCADE,
    grant_kind           TEXT NOT NULL,                       -- discriminant, e.g. 'system_metadata'
    grant_payload        BLOB NOT NULL,                       -- prost-encoded CapabilityGrantProto
    binding_kind         TEXT NOT NULL,                       -- 'session' | 'task' | 'user'
    label_prefix         TEXT NOT NULL,
    introduced_in_phase  INTEGER NOT NULL,                    -- documents which phase added this template
    created_at           TEXT NOT NULL                        -- RFC 3339 with 'Z'
);

CREATE INDEX idx_templates_role ON capability_templates(role_id);
CREATE INDEX idx_templates_kind ON capability_templates(grant_kind);

CREATE TABLE capabilities (
    id                  TEXT PRIMARY KEY NOT NULL,            -- UUID v4
    parent_id           TEXT REFERENCES capabilities(id),     -- attenuation edge
    grant_kind          TEXT NOT NULL,                        -- discriminant of CapabilityGrant
    grant_payload       BLOB NOT NULL,                        -- prost-encoded CapabilityGrantProto
    owner_user          TEXT NOT NULL REFERENCES users(id),
    bound_to_task       TEXT,                                 -- FK to tasks(id) added in Phase 5
    bound_to_session    TEXT REFERENCES sessions(id),
    issued_by_session   TEXT NOT NULL REFERENCES sessions(id),
    issued_at           TEXT NOT NULL,                        -- RFC 3339 with 'Z'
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
