# future/0088 — `destroy()` records `Killed { signal: 9 }` whether or not either kill path worked

> **Status:** Open
> **Kind:** defect
> **Severity:** medium
> **Blocking:** A failed kill/delete can leave a confined payload running after
> its active entry and persisted row have been retired. The daemon then has no
> ordinary lifecycle handle for that process, in addition to recording a false
> `Killed { signal: 9 }` reason.
> **First flagged:** repo-correctness hardening, the pre-merge review round
> (2026-08-20).
> **Owner:** founder

## What happens

`NativeLinuxBackend::destroy` writes
`mark_sandbox_terminated(.., TerminationReason::Killed { signal: 9 })`
unconditionally. Above it, both kill routes are best-effort and neither result
is consulted:

- `Container::load(..)` ⇒ `container.kill(SIGKILL, true)` — result discarded
  (`let _ =`), then a bounded wait for `/proc/<pid>` to disappear that may time
  out, then `container.delete(true)` — also discarded.
- `Container::load` fails ⇒ the identity-checked `cgroup.kill` fallback, whose
  write error is logged at WARN and then ignored.

So a `destroy` that killed nothing — including a failed libcontainer kill/delete
or libcontainer state gone AND `reconcile_kill_target` returning `None`
(identity mismatch, or the cgroup path absent) — records the same `killed:9` as
one that worked. Because `destroy` also removes the active entry and proceeds to
the terminal row write, a failed kill can leave a still-running, confined
payload untracked by the ordinary runtime lifecycle.

## Why it is worth a note

This is the opposite posture from the Windows reconcile decision taken in the
same review round, where a shutdown that could not be confirmed leaves the rows
ACTIVE precisely so the metadata never claims something the daemon did not
observe. The two paths disagree about whether an unconfirmed teardown may be
recorded as a completed one.

The Linux observation signal is weaker than the Windows one — the container's init is a
grandchild the daemon cannot `wait()` (the observation-based-`TerminationReason`
invariant), so `destroy` genuinely cannot confirm death the way the helper's
`ShutdownUvm` reply can. That is an argument for the record being *approximate*,
not for it being *unconditional*.

## What to decide

1. Whether the fallback arm should record something weaker than `killed:9`
   when `reconcile_kill_target` returned `None` — the row is being terminated
   on an operator's say-so, and `Killed` is an observation-shaped reason.
   `TerminationReason` is an append-only discriminant set, so a new variant is
   a wire decision.
2. Whether a failed teardown must retain enough active/identity state for a
   later retry, rather than allowing the process to become untracked.
3. Or whether `Killed { signal: 9 }` should be read as "destroy was executed",
   not "a kill was observed to land" — in which case the invariant text should
   say that, since `TerminationReason` is documented as observation-based. That
   ruling alone would not resolve the possible live-process leak.

This needs a lifecycle ruling, not only a wording patch, which is why it remains
deferred rather than changing the Linux destroy path in this branch.
