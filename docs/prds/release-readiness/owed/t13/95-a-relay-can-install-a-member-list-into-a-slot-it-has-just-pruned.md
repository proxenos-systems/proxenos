# owed/release-readiness/t13/95 — A relay can install a member list into a slot it has just pruned

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** The arbiter's line, not an operator ruling (the gate ruling rr-join-q2-gate-1 is
> the operator's; the fallback due date is the arbiter's, and the operator may relax it): nothing
> for this beta; fixed with the relay door's gate work (R2), which the operator has already ruled
> must close this window for both the door and a member's publish; if R2's code does not land,
> due before the public production release.
> **Filed:** 2026-11-14 — proxenos-cf, on rr-arbiter-session's direction, from the join-ceremony
> design's plan 2 (the join design branch at `3b9aaef0`); number assigned by proxenos-cf

*Severity medium is the filer's proposal; the severity is the operator's call, pending.*

## The gap

READ, not run (the join-ceremony design session's read of today's agora at origin/main
`09a8ab52`, in its plan 2; not re-read by cf beyond these lines):

- Every intake reaches a slot's install gate through ONE function: the boot seed, a same-epoch
  re-evaluation and a member's publish (`crates/proxenos-agora/src/slots.rs` :300-356). It checks
  that the slot is still registered (:327) and then calls the gate (:339).
- Pruning marks a slot as no longer registered under the registry's write lock and the slot's
  live-connection lock (`slots.rs` :792-831). The gate serializes on its own install mutex
  (`crates/proxenos-agora/src/store.rs` :402). Nothing is common to the check and the prune.
- So a prune can land between the check and the commit. The install then goes into a slot that
  is no longer registered, and it advances the root's shared epoch floor from a member set that
  nothing sweeps: the outcome the check's own comment says it exists to prevent (`slots.rs`
  :320-331).

What a hit costs is not run or measured: how wide the window is, how often a prune meets an
install, and what a floor advanced from an unswept set does to the mesh's next publish.

## What is owed

The intended fix is R2's gate work under rr-join-q2-gate-1: the final decision as ONE step with
pruning, so "still registered" is decided in the same step as the commit, for a member's publish
as for the door. A publish's condition stays "still registered", not "filled" (a publish is how an
empty slot fills in its warming window, `store.rs` :430-451). R2 reports whether its change sits at
the shared entrance (and so also covers the boot seed and the re-evaluation) or per intake; if per
intake, the other two remain owed here. Close with a pin proved to discriminate: a prune
interleaved between the check and the commit leaves the slot uninstalled and the floor unchanged,
for each intake the fix covers.

## Related

- The join-ceremony design, plan 2 (the relay door's gate; rr-join-q2-gate-1).
- R2's kickoff (the report line on where the gate change sits).
