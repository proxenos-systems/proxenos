# owed/release-readiness/t13/54 — an egress notice publish racing teardown can leave the control directory

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** fix-optimization
> **Blocking:** None: Nothing a user sees: a torn-down sandbox's control directory, holding only
> notice text, can stay until the next daemon start's reconcile removes it (rr-owed-bulk-1117-1).
> **Filed:** 2026-11-04 — release-readiness refusal legibility (future/0214), local review round 2's pre-check (the review cap); ruled owed rather than a residual line by the arbiter; number claimed from proxenos-cf

## The gap

On the container tier a refused CONNECT publishes its egress notice line into the sandbox's control
directory (`<state_dir>/sandbox-sockets/<id>/egress-refusal`, staged under a sibling name and renamed
into place). The publish runs on the connection's own clone of the registered policy entry, so it
can still be running when the sandbox is torn down: teardown unregisters the policy, then
`remove_dir_all`s the control directory. If the publish's staging `open(O_CREAT | O_EXCL)` or its
rename lands between `remove_dir_all`'s directory read and its final `rmdir`, the `rmdir` fails
`ENOTEMPTY` (the error is ignored), and the directory, holding `egress-refusal` or a
`.egress-refusal.<uuid>` staging file, stays until the next daemon start's reconcile wipe.

## Bounds

- No security effect: the directory is the torn-down sandbox's own, holds only notice text (no host,
  no guest byte), and no guest reads it after teardown.
- Bounded in time: the next start's `reconcile_at_startup` removes it.
- Not covered by a test: only a publish into an ALREADY-removed directory is pinned
  (`a_failed_publish_never_changes_the_answer`).

## Candidate fixes

1. A shared "closed" flag on the notice, set by `unregister_sandbox_policy` and checked under the
   notice's lock before any write: a publish after unregister writes nothing.
2. Retry the directory removal once the registry entry's last clone drops.
