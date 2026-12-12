# future/0301 — The first store owner is filtered by a hard-coded LocalSystem SID

> **Status:** Open
> **Kind:** design-input
> **Blocking:** **The first signed Windows binary** (rr-sweep-picks-1): fixed
> before it ships; accepted at the source gate (PRD SRC-2) and named in
> `docs/security-posture.md`. On an empty store, the first connecting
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
