# future/0301 — The first store owner is filtered by a hard-coded LocalSystem SID

> **Status:** Resolved
> **Kind:** design-input
> **Resolved:** release-readiness owed wave (2026-12-23) — only the account that
> proxd runs as can become the owner of an empty store, checked at the dispatch
> door (rr-first-owner-1). See "What closed it".
> **Blocking:** **The first signed Windows binary** (rr-sweep-picks-1): fixed
> before it ships; accepted at the source gate (PRD SRC-2) and named in
> `docs/security-posture.md` until its fix. On an empty store, the first connecting
> principal becomes its owner (the rule `future/0262` §Bounds states), and
> the gortyn/phase-8 security review's W4 fix refuses that only for
> `LocalSystem`, by naming its SID in the platform-neutral identity store.
> A SYSTEM-run seat would therefore never get an owner, and any other
> non-SYSTEM principal that reaches an empty store first still becomes its
> owner.
> **Trigger:** the service-seat work (a proxd run as `LocalSystem` must
> redesign owner bootstrap anyway), or any second non-SYSTEM principal that
> can reach an empty store's IPC door.
> **Related:** `future/0262` (the "owner = first connection" residual on an
> empty store, which W6 sharpened); `future/0028` (a standalone, server-shaped
> proxd); the gortyn/phase-8 code security review record's W4 row and
> §The #667 review round.

## What closed it

The alternative below. `crates/proxenos-kernel/src/dispatch/owner.rs` compares the
peer's OS identity with proxd's own. A match may create the owner; every other
peer goes to the new `IdentityStore::local_user`, which looks up and never
creates. The store names no platform SID any more. The questions of the last
section are answered so:

- **Who:** proxd's own account only. A proxd that runs as `LocalSystem` creates
  no owner; who owns such a seat is left to `future/0028`.
- **Where:** the dispatch door.
- **A store whose owner is already SYSTEM:** none is known, and the rule changes
  nothing for an owner that is stored: it is still looked up and served.

If proxd cannot read its own identity, nobody can create the owner until it
reads, and proxd logs a warning. Pinned by the tests in `owner.rs`, one of them
over a real pipe on Windows. Not pinned: that the door hands over proxd's
identity and not the peer's, which only a second account can show.

The rest of this note is as it was filed.

## What is there today

`crates/proxenos-identity/src/sqlite.rs` (W4's fix, `d2196a27`) refuses to
auto-create the owner when the first OS user is `LocalSystem`
(`S-1-5-18`). The host pipe's DACL keeps its SYSTEM entry (operator ruling,
2026-10-16), so this refusal is what stops a SYSTEM client from owning a
fresh store. The invariants.md wording for it was approved on 2026-10-16.

## The alternative

#667's review round (2026-10-16) proposed a different shape: require the
first owner to be the daemon's OWN account, checked at the dispatch door by
comparing the peer's SID with the daemon's, instead of naming LocalSystem in
the platform-neutral store. That closes the empty-store residual for every
other principal too, and keeps platform SIDs out of `proxenos-identity`.

The operator kept W4 as it is and asked for this to be revisited
(2026-10-16). It is not done now because it changes the owner-bootstrap
rule, which is normative, and because the one shape that needs it, a seat
whose daemon runs as `LocalSystem`, does not exist yet.

## What a revisit decides

- Who may own an empty store: the daemon's own account only, or an
  operator-named principal (needed when the daemon runs as `LocalSystem`).
- Where the check lives: the dispatch door, which knows the daemon's SID, or
  the store, which today does not.
- What happens to a store whose owner is already SYSTEM (none is known; W4
  prevents new ones).
