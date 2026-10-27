# owed/release-readiness/t11/07 — future/0155's create append-failure arm orphans on Unaddressable on a non-operator path
> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Filed:** 2026-10-26 — PR #766's `/review medium opus` (run 40438224814, finding at native_linux.rs:1067) raised it for the t11/03 rollback; this is the same shape in the arm #766 leaves unchanged; arbiter ruling rr-t11-03-5; number claimed by proxenos-cf

## The gap

The rule this touches is CLAUDE.md §Sandboxing: "`TerminationReason` is
observation-based … unaddressable destroy is `Orphaned`, never `Killed`".
`Orphaned` is destroy's verdict: a destroy is the operator's handle on the
sandbox. A path nobody asked for keeps the row ACTIVE on the same evidence.
That is the wall-clock arm's reading, as stated in `close_with_stop`'s comment
(`crates/proxenos-sandbox/src/backend/native_linux.rs`, the `DestroyOutcome::Unaddressable` arm of `close_with_stop`).

`NativeLinuxBackend::create` runs a rollback when its `sandbox.created` append
fails (future/0155: the arm in `create` that follows the `sandbox.created` append and calls `close_with_stop(sandbox_id, Self::stop_container)`). That rollback is
`close_with_stop`, destroy's own gated close. On `Unaddressable` it:
- closes the row `Orphaned`;
- tears down the host state;
- removes the bundle and container-root dirs.

`Unaddressable` means the libcontainer state did not load and the pid's
cgroup could not be proved to be this sandbox's, so no kill was issued. A
container still running at that point is then left with no ACTIVE row. The
next start's reconcile walks only ACTIVE rows, so it never finds that
container.

#766 fixed the same shape in the t11/03 rollback, which now closes a row only
on an observed death (ruling rr-t11-03-5). It left this arm unchanged by that
ruling: the arm's `Orphaned` mapping was ruled with the operator's non-veto,
so it is reconsidered here, not patched in passing.

## Bounds

- Reaching it needs two faults at once:
  - the `sandbox.created` append fails;
  - the stop that follows finds nothing addressable. `Container::load` fails
    on a container that started moments earlier, AND the cgroup identity
    check refuses.
- The sandbox is confined throughout. No run becomes unconfined.
- Keeping the row ACTIVE (the candidate fix below) buys a retry, not a
  kill: the next start's reconcile kills through the libcontainer state, or
  the identity-checked cgroup, only when either is readable by then;
  otherwise it orphans the row `backend_unreachable` and kills nothing.
- The supervisor is already spawned in this arm. Whether it still observes
  the init's exit after `teardown` has removed the entry is not checked here.

## Candidate fixes

- Give the append-failure arm the t11/03 rollback's reading. On a
  non-operator close, `Unaddressable` keeps the row ACTIVE with every dir for
  reconcile. That means a close-with-stop variant, or a flag, so that only
  `destroy()` orphans.
- Or keep the arm as it is and state the residual in future/0155's record.
