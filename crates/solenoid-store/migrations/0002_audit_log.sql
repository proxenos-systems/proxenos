-- Migration 0002: audit log.
--
-- Creates the hash-chained audit_entries table and inserts the genesis
-- (sequence 0) row. The genesis row's timestamp and entry_hash are
-- canonical values pinned by solenoid-audit:
--   timestamp  == solenoid_audit::GENESIS_TIMESTAMP  ('1970-01-01T00:00:00Z')
--   entry_hash == solenoid_audit::GENESIS_HASH       (SHA-256 of the row
--                                                     under the hash format
--                                                     documented in
--                                                     solenoid-audit/src/hash.rs)
-- SqliteAuditLog::open asserts this equivalence at daemon startup; the
-- const and this literal must stay in lockstep. See also the test
-- `genesis_hash_matches_computation` in solenoid-audit.
--
-- The `actor_sandbox` column is forward-declared per the Phase 1 PRD so
-- Phase 4 can populate it without an ALTER TABLE. Foreign keys for
-- `actor_task` (Phase 5) and `actor_sandbox` (Phase 4) are added by later
-- phases' migrations.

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
-- solenoid-audit's GENESIS_TIMESTAMP and GENESIS_HASH constants, and are
-- verified at daemon startup.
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
