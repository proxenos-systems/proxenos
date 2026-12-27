# future/0238 — A destroy whose row write fails leaves an ACTIVE row no retry can close

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** Nothing — a pre-existing shape (main `70f60f97`), filed from PR #607's review
> (R1, release-readiness T7a, 2026-10-12). The sandbox is stopped and every host-side
> resource released; only the row stays ACTIVE, and the next daemon start's reconcile orphans
> it. The coordinator schedules it.
> **Owner:** founder

## What happens

`destroy()` observes the init (or the Firecracker VMM) dead, claims the row
(`destroy_owns_cleanup`), removes the active entry and releases the host-side
state, and only THEN writes the terminal row. If that
`mark_sandbox_terminated` write fails (a transient SQLite `BUSY` or I/O
error), the sandbox is stopped and everything is released, but the row stays
ACTIVE, with no `sandbox.destroyed`.

A retried `destroy()` then finds no entry, takes the idempotent no-entry arm,
and returns `Ok(())` with nothing written. The row stays ACTIVE until the next
daemon start, whose `reconcile_at_startup` orphans it (native Linux records
`pid_dead`, or `backend_unreachable` for a live or recycled pid; Firecracker's
`orphan_active_rows` records `daemon_restart`). The
create rollback of future/0155 runs the same close, so it has the same shape.

Pre-existing on main `70f60f97`:
`crates/proxenos-sandbox/src/backend/native_linux.rs:1098-1109` (claim, then
`teardown` removes the entry, then `mark_sandbox_terminated(...).await?`) and
`crates/proxenos-sandbox/src/backend/firecracker.rs:1412-1454` (the entry is
removed under the `active_vms` write lock, then
`mark_sandbox_terminated(...).await?`). PR #607 moved that code into
`close_with_stop` / `close_vm` without reordering it, then (#607 R1, Option B)
made the failure say what it is. It now logs ERROR "released, but its terminal
row write failed … a retried destroy will not close it" and returns
`SandboxError::Backend("sandbox <id> is stopped [native Linux Unaddressable:
orphaned (nothing addressable, no stop issued)] but its terminal row could not
be written …; the next daemon start's reconcile closes it")`, which reaches the
wire as `internal` (`proxenos-kernel/src/dispatch/sandbox.rs`
`sandbox_error_wire_code`).

Since 2026-12-25 a `destroy()` on macOS and Windows says the same and logs the
same ERROR (`row_write_failed`). A Windows VM that outlived the last proxd is
the exception: after a degraded start its row stays known, so the next
`destroy()` closes it, and the error says so.

That exception reaches further than its own case. On Windows, a row that a
failed write left ACTIVE is kept as such a survivor too when the next start is
degraded. A `destroy()` then closes it as `Killed { 9 }` with its own
`sandbox.destroyed`, although the sandbox ended earlier, by itself, at its wall
clock or by another destroy.

A supervisor has the same path: when a sandbox ends by itself, or at its wall
clock, and that row write fails, the terminal event is appended but the row
stays ACTIVE until the next daemon start. All four supervisors dropped the
error; since 2026-12-25 they log one ERROR.

Since 2026-12-25 a supervisor tries again, after 10, 20, 40, 80 and 160 s
(`UnwrittenRow` in `backend/mod.rs`), and the ERROR comes when all five new tries have
failed. An event that the audit log did not take goes first: the row is written only
when the event is in the log. If all fail, the row stays ACTIVE until the next daemon
start, as before. A `destroy()` during the tries finds no entry and answers `Ok(())`.
One case is left: the first row write reports an error although it landed, and the event
then fails in every try. The ERROR then says that the row is ACTIVE, which it is not,
and no event is there.

The container tier's start-up reconcile (`native_linux.rs`) still drops the same
error and appends `sandbox.orphan_reconciled` all the same; the row then closes at
the next start that can write it. That tier gets no more work before 1.0
(rr-container-tier-1), so this gap stays open.

## The fix it wants (Option A)

Keep the entry until the write lands. Claim, write the row, and only then tear
down, unregister the pid and remove the directories. On a write failure,
un-claim (`destroy_owns_cleanup = false`) and return `Err`, so a retry re-runs
the observed close.

Consequences to rule on:
- **Reason attribution.** Un-claiming re-opens the supervisor's path. If its
  pidfd observation reaches the gate before the retry, it writes the row
  itself, as `Killed { 9 }` from the destroy hint (or OOM, or a wall-clock
  signal), and appends `sandbox.unexpected_termination`, not the operator's
  `sandbox.destroyed`. That is the future/0087 shape.
  (2026-12-22, ruling rr-late-destroy-plan-1: when the hint decides that
  reason, the supervisor now appends `sandbox.destroyed`, with the capability
  and reason of the destroy whose kill was delivered first. What is left of this
  consequence is an exit whose reason is not the hint's, or whose first
  delivered kill was a create rollback's.)
- **A window.** The row reads terminated while the host-side state (listeners,
  egress registration) is still up for one SQLite `UPDATE`.
- **Normative text.** It reorders `destroy()`'s documented outcomes
  (invariants.md, the future/0088 D2 paragraph).

The remaining defect even with Option A: a retried `destroy()` on an
entry-less ACTIVE row still returns `Ok(())` with no `sandbox.destroyed`. A
candidate fix: the no-entry arm reads the row and returns `Err` while it is
ACTIVE, instead of assuming that "no entry" means "closed".

## Pinned as it stands

`native_linux::tests::a_failed_row_write_after_an_observed_stop_says_so_and_a_retry_cannot_close_it`
and `firecracker::tests::a_failed_row_write_after_an_observed_vmm_death_says_so`
inject the fault with a SQLite trigger that aborts every `UPDATE` of
`sandboxes`. Each asserts the distinct error, one ERROR, and an ACTIVE row
with no entry. Each also asserts the residual this item wants removed: a
retried close reads "no entry" and closes nothing. Option A turns that
residual assertion red, deliberately.
