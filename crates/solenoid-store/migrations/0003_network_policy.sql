-- Migration 0003: network policy scaffolding
--
-- Lands the schema for v1.0/phase-3 (network policy framework). At
-- this migration's commit, the columns and the new
-- `network_connections` table are unused at runtime — no daemon
-- path issues a `NetworkingMode::DnsAllowList` sandbox yet, and the
-- daemon-side egress proxy hasn't shipped. The schema lands up
-- front so the migration log stays monotonic across the 10
-- milestones of v1.0/phase-3; later milestones land as pure code.
--
-- FK on `network_policy_capability_id`:
--   Capabilities are soft-deleted via `capabilities.revoked_at`,
--   never row-deleted. So this FK never dangles in practice and
--   ON DELETE CASCADE is unnecessary. This matches the existing
--   `sandboxes.authorizing_capability` FK in migration 0002.
--
-- FK on `network_connections.sandbox_id`:
--   Sandboxes ARE row-deleted at the end of their lifecycle (after
--   any pending audit chain handling). Cascade so in-flight rows
--   for a vanished sandbox don't outlive it. The hash-chained audit
--   log keeps the canonical record; this table is for queryability
--   only.

-- =============================================================================
-- 1. ALTER sandboxes
-- =============================================================================

ALTER TABLE sandboxes
  ADD COLUMN network_policy_blob BLOB;
  -- prost-encoded NetworkPolicyProto; NULL when
  -- networking_mode != DnsAllowList. Populated by the
  -- create-time path that lands in milestone N.4 (Linux) / N.5 (macOS).

ALTER TABLE sandboxes
  ADD COLUMN network_policy_capability_id TEXT REFERENCES capabilities(id);
  -- The NetworkPolicy capability the proxy re-checks on every
  -- connection. NULL when networking_mode != DnsAllowList.

-- =============================================================================
-- 2. network_connections — informational view of recent connections
-- =============================================================================
--
-- The hash-chained audit log (audit_entries) is the canonical
-- record of every connection event; this table mirrors the same
-- decisions for queryability without scanning the audit log. The
-- `list_recent_network_events` IPC RPC (tag 61) queries this
-- table directly. Inserts happen in the daemon-side proxy at
-- accept time (started_at, decision, reason) and at close time
-- (ended_at, bytes_*).
--
-- Reason strings come from the append-only set documented in
-- `crates/solenoid-audit/src/lib.rs::NETWORK_DENIAL_REASONS`.
-- No CHECK constraint (matches `handle.use_denied` precedent);
-- the per-emitter discipline plus the round-trip smoke test in
-- solenoid-audit are the enforcement.
--
-- All timestamps are RFC 3339 with the 'Z' suffix, matching the
-- `audit_entries.timestamp` and `sandboxes.created_at` columns.

CREATE TABLE network_connections (
    id                  TEXT PRIMARY KEY NOT NULL,                                    -- UUID v4 = event_id
    sandbox_id          TEXT NOT NULL REFERENCES sandboxes(id) ON DELETE CASCADE,
    recipe_id           TEXT,                                                         -- nullable; not all sandboxes come from recipes
    destination_host    TEXT NOT NULL,
    destination_port    INTEGER NOT NULL,
    protocol            TEXT NOT NULL,                                                -- 'https' | 'http' | 'ssh' | 'tcp'
    decision            TEXT NOT NULL,                                                -- 'allowed' | 'denied'
    reason              TEXT,                                                         -- nullable; append-only set per audit reason discriminants
    bytes_uploaded      INTEGER NOT NULL DEFAULT 0,
    bytes_downloaded    INTEGER NOT NULL DEFAULT 0,
    started_at          TEXT NOT NULL,                                                -- RFC 3339 with 'Z'
    ended_at            TEXT                                                          -- nullable; RFC 3339 with 'Z' once set
);

CREATE INDEX idx_network_connections_sandbox    ON network_connections(sandbox_id);
CREATE INDEX idx_network_connections_recipe     ON network_connections(recipe_id);
CREATE INDEX idx_network_connections_decision   ON network_connections(decision);
CREATE INDEX idx_network_connections_started_at ON network_connections(started_at DESC);
