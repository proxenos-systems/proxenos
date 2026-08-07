-- SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
-- Copyright 2026 Proxenos Systems PBC
--
-- byzantion/10.3: the rail-agnostic subscription store, birth schema.
--
-- This is the ee/ workspace's OWN migration set, append-only from birth (the
-- root-store discipline); the root workspace's migrations (ending at 0006)
-- are untouched by anything under ee/.
--
-- One row = one subscription grant for one mesh root. Timestamps are INTEGER
-- unix seconds (the voucher API's arithmetic domain) — a deliberate
-- divergence from the root store's RFC-3339 TEXT convention, which is
-- audit-hash-load-bearing there and irrelevant here.

CREATE TABLE subscriptions (
    id                   INTEGER PRIMARY KEY,
    -- 64 lowercase hex chars: SHA-256 over the mesh root's 65-byte SEC1
    -- public key (proxenos_mesh_cert::root_pub_hash — the app-fingerprint
    -- preimage and the 10.2 relay slot key).
    root_pub_hash        TEXT    NOT NULL,
    -- The billing rail, BOTH discriminants from birth (ADR 0028):
    -- 'app_store' (the 10.4 IAP rail) | 'comp' (operator-granted, CLI-only).
    -- Append-only vocabulary.
    rail                 TEXT    NOT NULL CHECK (rail IN ('app_store', 'comp')),
    -- The rail's own subscription identity (app_store: the Apple
    -- originalTransactionId); NULL for comp. H5(a): the UNIQUE constraint
    -- below makes one Apple transaction bind at most one row — SQL
    -- NULL-distinct semantics exempt comp rows by construction.
    rail_subscription_id TEXT,
    status               TEXT    NOT NULL CHECK (status IN ('active', 'inactive')),
    -- Unix seconds, EXCLUSIVE upper bound (a mint requires now < end);
    -- NULL = never expires (the open-ended comp).
    current_period_end   INTEGER,
    -- H5(a) rebind bookkeeping, columns from birth. The rebind LOGIC (the
    -- deactivate-prior transaction + the ~3/period rate refusal) is 10.4's
    -- /v1/subscribe; 10.3 ships schema only.
    rebind_count         INTEGER NOT NULL DEFAULT 0,
    rebound_at           INTEGER,
    created_at           INTEGER NOT NULL,
    updated_at           INTEGER NOT NULL,
    UNIQUE (rail, rail_subscription_id)
);

CREATE INDEX subscriptions_root ON subscriptions(root_pub_hash);
