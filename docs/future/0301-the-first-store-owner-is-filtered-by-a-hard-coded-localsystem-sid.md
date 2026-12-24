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
reads, and proxd logs a warning. Pinned by four tests in `owner.rs`, one of them
over a real pipe on Windows, and by one in the identity store; the runs are under
"Proof". Not pinned: that the door hands over proxd's identity and not the peer's,
which only a second account can show.

`a_foreign_peer_racing_the_daemons_account_never_becomes_owner` is a check, not a
proof: without the rule it fails only when the other account wins the store's lock,
and that is chance.

## Proof (2026-12-23, #1051)

One batch at `155e4ff62e21a481cda1ed3c924e7db2dfbc8c57` on a Windows 11 box, without
administrator rights, with its predictions frozen before the run. Each splice takes one
rule away and fails its test with the predicted message; each control is the same test
without a splice. One test per run.

| Taken away | Test | Splice (MET, 1 failed) | Control (VIOLATED, 1 passed) |
|---|---|---|---|
| The peer is compared with proxd's account | `only_the_daemons_own_account_may_create_the_owner_table` | `20261224-022313Z-31664-000000` | `20261224-022148Z-5836-000000` |
| A proxd that runs as `LocalSystem` creates no owner | `only_the_daemons_own_account_may_create_the_owner_table` | `20261224-022322Z-12688-000000` | `20261224-022148Z-5836-000000` |
| A guest or a mesh peer creates no owner | `only_the_daemons_own_account_may_create_the_owner_table` | `20261224-022328Z-3692-000000` | `20261224-022148Z-5836-000000` |
| The rule decides at the door | `a_foreign_peer_on_an_empty_store_creates_nothing` | `20261224-022334Z-20428-000000` | `20261224-022144Z-30880-000000` |
| An identity that does not read creates nobody | `an_unreadable_daemon_identity_creates_nobody_and_still_serves_the_owner` | `20261224-022341Z-9232-000000` | `20261224-022146Z-21724-000000` |
| proxd reads its own real SID | `the_daemons_own_pipe_client_creates_the_owner` | `20261224-022348Z-16080-000000` | `20261224-022149Z-20664-000000` |
| `local_user` never creates | `local_user_finds_the_owner_and_never_creates` | `20261224-022309Z-9964-000000` | `20261224-022207Z-14928-000000` |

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
