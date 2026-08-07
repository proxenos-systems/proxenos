-- SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
-- Copyright 2026 Proxenos Systems PBC
--
-- byzantion/10.4: the columns the App Store rail needs.
--
-- Append-only, like every migration in this workspace's own set (the root
-- workspace's migrations are untouched by anything under ee/ and still end at
-- 0006). SQLite ALTER TABLE ADD COLUMN is the whole change — no table rewrite,
-- no backfill: every existing row is a `comp` row, and every column added here
-- is either NULL-meaningful or defaulted.
--
-- Timestamps continue 0001's convention: INTEGER unix SECONDS, except
-- last_event_signed_date which is Apple's own MILLISECONDS (see below).

-- The product the subscription was bought as (Apple's productId, e.g. the
-- monthly or yearly member of the one subscription group). Named `plan`
-- because the data-inventory contract in the PRD names it that, and it stays
-- rail-agnostic: a future Stripe row puts its price id here.
-- NULL for comp rows — an operator grant has no product.
ALTER TABLE subscriptions ADD COLUMN plan TEXT;

-- Apple's environment for THIS row ('Production' | 'Sandbox'; 'Xcode' only
-- ever in a storekit-dev build). Recorded per row, not merely globally,
-- because a store file can outlive a deployment's configuration and a sandbox
-- row must stay identifiable as one forever. NULL for comp rows.
ALTER TABLE subscriptions ADD COLUMN environment TEXT;

-- The `signedDate` of the most recent Apple artifact folded into this row, in
-- Apple's MILLISECONDS (deliberately NOT converted to seconds: Apple can emit
-- several events inside one second, and a seconds-granularity guard would let
-- a stale one overwrite a fresh one).
--
-- This is the replay/ordering guard. Apple retries notifications for days and
-- does not guarantee order, so an EXPIRED delivered after a DID_RENEW must not
-- deactivate a row that has since renewed. Every fold compares against this
-- and ignores anything not strictly newer.
ALTER TABLE subscriptions ADD COLUMN last_event_signed_date INTEGER;

-- H5(a) rebind history. When an Apple transaction is rebound to a DIFFERENT
-- mesh root, the prior row is deactivated and its rail_subscription_id is
-- moved here — because UNIQUE(rail, rail_subscription_id) permits exactly one
-- live holder of a transaction id, while NULL is distinct in SQL and so any
-- number of superseded rows may retain their history.
--
-- Keeping the dead row (rather than overwriting root_pub_hash in place) is
-- what makes trial-farming across meshes visible at all, and it keeps a
-- rebound-away root answering `subscription_inactive` rather than
-- `unknown_root`.
ALTER TABLE subscriptions ADD COLUMN superseded_rail_subscription_id TEXT;
