-- SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
-- Copyright 2026 Proxenos Systems PBC
--
-- release-readiness T8.5: the free relay registrations (ADR 0028 rule 6).
--
-- One row = one mesh root registered for the free relays. The two columns are
-- ALL that is held about it, on purpose:
--   * no created_at or updated_at, and the end is rounded up to a 30-day grid,
--     so a row does not say on which day its mesh registered;
--   * WITHOUT ROWID, because a rowid counts up and would keep the order in
--     which meshes registered. SQLite keeps that order inside a page too, so
--     the hourly clean-up writes the table again in the order of the hashes.
-- A further column needs the same thought, and a line in the data inventory.

CREATE TABLE basic_registrations (
    -- 64 lowercase hex chars, the recipe of subscriptions.root_pub_hash.
    root_pub_hash TEXT    NOT NULL PRIMARY KEY,
    -- Unix seconds, EXCLUSIVE: the registration is live while now < expires_at.
    expires_at    INTEGER NOT NULL
) WITHOUT ROWID;
