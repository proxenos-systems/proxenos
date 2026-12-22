# owed/release-readiness/t13/54 — an egress notice publish racing teardown can leave the control directory

> **Status:** Fixed
> **Kind:** limitation
> **Owed-because:** fix-optimization
> **Filed:** 2026-11-04 — release-readiness refusal legibility (future/0214), local review round 2's pre-check (the review cap); ruled owed rather than a residual line by the arbiter; number claimed from proxenos-cf
> **Fixed:** PR #1000 (2026-12-21) — shipped crates/proxenos-sandbox/src/egress/notice.rs::close: unregistering a sandbox closes its notice, and no write of it starts after that; deviation teardown waits 5 s at most, then WARNs: a write that had already started may still land after it, and the control directory may then stay until the next start, as before; pin crates/proxenos-sandbox::unregistering_waits_for_a_running_notice_and_ends_the_rest, runs 20261222-054418Z-1030253-000000 MET 0/1, 20261222-054434Z-1036169-000000 MET 0/1 and 20261222-054455Z-1042091-000000 MET 0/1; pin crates/proxenos-sandbox::close_stops_waiting_for_a_queued_write_and_the_write_writes_nothing, runs 20261222-054306Z-1009349-000000 MET 0/1 and 20261222-054323Z-1015253-000000 MET 0/1; applies when a container sandbox is torn down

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
