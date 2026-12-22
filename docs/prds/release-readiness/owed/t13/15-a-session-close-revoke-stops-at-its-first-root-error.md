# owed/release-readiness/t13/15 — a session-close revoke stops at its first root error

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Filed:** 2026-10-25 — the adversarial read of owed/release-readiness/t13/04's fix (finding F7, pre-existing); filed on the arbiter's ruling rr-t13-04-7 the same day
> **Fixed:** PR #998 (2026-12-21) — shipped crates/proxenos-capabilities/src/store.rs::list_live_for_close; deviation neither filed candidate but a read of its own for the close, and a second pass over the live rows no root reached, and a revoke that ends on a loop of damaged parent ids, and a live capability whose parent was already revoked in the same session is now revoked too, and if the store does not answer the read at all nothing is revoked, as before; pin crates/proxenos-capabilities::a_session_close_revokes_past_a_grant_it_cannot_decode; run 20261222-052929Z-42294-000000 MET 1/2; applies when always

## Shipped first (2026-10-29; the snapshot exit is at the end)

The release-readiness audit-attribution branch (`release-readiness/audit-attribution`,
2026-10-29, with future/0156; the operator's ruling rr-audit-attribution-5 folded it in)
fixes the first candidate. `revoke_session_capabilities` tries every root, keeps the
first error and returns it after the last root. A root whose walk fails is logged at
ERROR and skipped. A root whose rows fail stays revoked: its bump fires and its other
rows are still appended (future/0156's revoke-wins order). Pinned by
`a_session_close_revokes_every_root_past_a_failed_one` (a failed row) and
`a_session_close_revokes_every_root_past_a_failed_walk` (a failed walk). Residual, unfixed: a failing
`list_by_session` snapshot still returns before any root (§Bounds, second bullet). The
kernel's WARN-and-close and the "refuse to report the session closed" candidate are
unchanged.

*Dated note (2026-11-17, rr-owed-verify, on the arbiter's word):* the titled gap is fixed
(8ea57b2e, 2026-10-29; PR #788, merged f1888fc2, 2026-10-30) and proved to discriminate at main
024850cb: splice A (`84116f8e62b6e729`, a failed row returns at once) discriminate
`20261118-001900Z-60255-000000` MET, 1 selected / 1 failed, first at the test file's
`engine.rs:888` (`engine::a_session_close_revokes_every_root_past_a_failed_one`); splice B
(`3a6b0dc936a9800f`, a failed walk returns at once) `20261118-001906Z-61003-000000` MET, 1 / 1,
at `engine.rs:964` (`engine::a_session_close_revokes_every_root_past_a_failed_walk`); control
`20261118-001649Z-32809-000000` VIOLATED, 3 selected / 3 passed (`proxenos-capabilities::integration`;
the batch is in `results/transcripts/T13s/`, where these rows are not one of the record's criteria).
The item stays Owed for the snapshot exit alone, which §Bounds now names; §The gap is kept as filed.

## The gap

`CapabilityEngineImpl::revoke_session_capabilities`
(`crates/proxenos-capabilities/src/engine.rs`, its per-root loop) revokes
each root's subtree in turn and returns at the FIRST error: a
`mark_descendants_revoked` failure, or a `capability.revoked` audit append
that fails after its subtree committed. The roots after it stay live.

The kernel's session close (`crates/proxenos-kernel/src/dispatch/mod.rs`
~376) logs a WARN on that error and closes the session anyway. `check`
compares binding ids only and never asks whether the bound session is open,
so the remaining session-bound grants keep passing under a closed session.
A launch's egress, mesh-dial, agent and credential authority is among them.
Their live egress tunnels survive too, by design, since t13/04 cuts on a
refusal, not on the revoke call.

## Bounds

Narrowed 2026-11-17: the per-root loop is fixed (the dated note above). What remains is the
snapshot exit.

- It needs the snapshot read itself (`list_by_session`) to fail during the session close. The
  function then returns before any root, the kernel WARNs and closes the session, and every grant
  bound to it stays live (found by rr-t13-11's adversarial read, 2026-10-29). Since
  owed/release-readiness/t13/11 the session is sealed first, so later mints are refused, but the
  grants it already held are not revoked.
- Nothing retries: there is no later sweep of a closed session's grants.
  The WARN is the only record of what remains.

## Candidate fixes (unverified)

- Attempt every root and collect the errors, returning the first (or a
  summary) only after the loop.
- Or revoke all of the session's roots in one store transaction, then
  append the audit rows. That moves the failure to all-or-nothing.
- Either way, the session close could refuse to report the session closed
  while live grants remain. That is a decision for the follow-up, since it
  touches `session.closed`'s ordering.

## Shipped (the snapshot exit)

The close no longer lists the session's capabilities whole. It reads only the live rows, and only
each one's id, parent and owner. A row whose id or owner it cannot read is logged and skipped, the
rest are revoked, and the error is returned at the end. A row whose parent id alone cannot be read is
revoked as a root.

After the roots, the close tries every other live row of the session that no walk has revoked: one in
a loop of damaged parent ids, or a sound row below a root whose walk failed. This pass ends at the
first storage error other than a column that cannot be decoded, because with the database locked each
try waits while the close holds every mint out. The walk itself now drops a row it has already seen,
so a close or a direct revoke ends on a loop of damaged parent ids.

What can still stay live:

- everything, if the store does not answer the close's read. The kernel still logs a WARN and closes
  the session, and nothing retries. This and the next line are owed/release-readiness/t13/193;
- after a storage error past the roots, whatever was not tried yet;
- a damaged row the close cannot start from, and what only it leads to. A damaged `revoked_at`,
  session id or parent id can hide a row from a close that returns `Ok`;
- a capability with a row below it whose id cannot be read. Its walk fails whole and is rolled back,
  so it stays live, and so does what only such a walk reaches.

A direct revoke of a capability whose grant cannot be decoded still fails: that is its own item.

The cited runs, at 5fa718f6 on macOS, predictions frozen first. Controls, each VIOLATED:
`20261222-052921Z-38636-000000` (3 passed), `20261222-053001Z-49031-000000` (4),
`20261222-053027Z-50649-000000` (2), `20261222-053045Z-51324-000000` (2) and
`20261222-053058Z-52027-000000` (2). Splices, each MET at the predicted assertion:

- the close decodes every row whole: `20261222-052929Z-42294-000000`, 1 passed, 2 failed;
- the first unreadable row ends the close: `20261222-052936Z-44179-000000`, 2 passed, 1 failed;
- the close reads revoked rows too: `20261222-052946Z-46534-000000`, 2 passed, 1 failed;
- its columns are decoded for all rows at once: `20261222-052953Z-48382-000000`, 2 passed, 1 failed;
- there is no second pass: `20261222-053007Z-49337-000000`, 1 passed, 3 failed;
- a row with an unreadable parent id is skipped: `20261222-053012Z-49578-000000`, 3 passed, 1 failed;
- the second pass goes on after a storage error: `20261222-053017Z-49843-000000`, 3 passed, 1 failed;
- a column that cannot be decoded ends the second pass: `20261222-053022Z-50156-000000`, 3 passed,
  1 failed;
- the walk keeps rows it has already seen: `20261222-053031Z-50877-000000`, 0 passed, 2 failed;
- S3 cut again, a root's failed row ends the close: `20261222-053049Z-51603-000000`, 1 passed,
  1 failed;
- S6 cut again, a root's failed walk ends the close: `20261222-053054Z-51793-000000`, 1 passed,
  1 failed;
- 11-A cut again, the close never seals: `20261222-053103Z-52210-000000`, 0 passed, 2 failed;
- 11-J cut again, the close seals after its read: `20261222-053108Z-52452-000000`, 1 passed, 1 failed.
